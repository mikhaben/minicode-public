#[path = "archive_ops.rs"]
mod archive_ops;
#[path = "archive_watch.rs"]
mod archive_watch;
#[path = "backup_save.rs"]
mod backup_save;

use gpui::{
    AppContext, Context, Entity, EventEmitter, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*,
};
use minicode_connection::machines::{MachineId, Machines};
use minicode_connection::minicode_client::Step;
use minicode_connection::minicode_protocol::Topic;
use minicode_connection::minicode_protocol::backend::BackendPermissionsTopic;
use minicode_connection::minicode_protocol::sessions::{
    ModelsList, ModelsListParams, SessionDeleteParams, SessionUpdateParams, SessionsDelete,
    SessionsUpdate,
};
use minicode_connection::minicode_protocol::settings::{
    FallbackModel, SettingKey, SettingsSet, SettingsSetParams, SettingsState, SettingsTopic,
    SettingsTopicParams,
};

use super::archives::{ArchiveEvent, ArchiveGroup, ArchivedChat, Archives};
use super::engine::{Engine, EngineEvent};
use super::permissions::Permissions;
use super::{DevicePreferences, Page, Settings, SettingsEvent};
use minicode_app_client::rules::settings::MachineSettings;
use minicode_minibot_logic::rules::subagents::archived_side_chats;

#[derive(Clone, Debug)]
pub enum SessionEvent {
    Closed,
    Device(DevicePreferences),
    Page(Page),
    System(SettingsEvent),
    Agent(EngineEvent),
}

impl From<&SettingsEvent> for SessionEvent {
    fn from(event: &SettingsEvent) -> Self {
        match event {
            SettingsEvent::Closed => SessionEvent::Closed,
            SettingsEvent::Device(preferences) => SessionEvent::Device(preferences.clone()),
            SettingsEvent::Page { page, .. } => SessionEvent::Page(*page),
            event => SessionEvent::System(event.clone()),
        }
    }
}

pub struct SettingsSession {
    pub settings: Entity<Settings>,
    pub engine: Entity<Engine>,
    pub routines: Entity<crate::routines::Routines>,
    pub archives: Entity<Archives>,
    pub permissions: Entity<Permissions>,
    pub machine: MachineId,
    machines: Entity<Machines>,
    feeds: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
    archive_feeds: Vec<Task<()>>,
    archive_projects: std::collections::HashMap<(MachineId, String), Task<()>>,
    archive_generation: u64,
    pub machine_settings: MachineSettings,
    permissions_feed: Option<Task<()>>,
    settings_epoch: u64,
    backup_save: Option<backup_save::PendingBackup>,
    backup_queued: Option<Vec<FallbackModel>>,
}

impl EventEmitter<SessionEvent> for SettingsSession {}

impl SettingsSession {
    pub fn new(
        machines: Entity<Machines>,
        machine: MachineId,
        name: String,
        local: bool,
        data_root: &std::path::Path,
        page: Page,
        cx: &mut Context<Self>,
    ) -> Self {
        let engine = cx.new(Engine::new);
        let archives = cx.new(|_| Archives::new(machine.clone(), name.clone(), Some(7)));
        let permissions = cx.new(|_| Permissions {
            report: None,
            machine_name: name.clone(),
            local,
            error: None,
        });
        let routines = crate::routines::open(machines.clone(), machine.clone(), name.clone(), cx);
        routines.update(cx, |routines, _| routines.in_settings = true);
        let machine_pages =
            crate::machines::pages(machines.clone(), machine.clone(), name.clone(), cx);
        let settings = cx.new(|_| {
            let mut settings = Settings::new(data_root, page);
            settings
                .pages
                .insert(Page::Routines, routines.clone().into());
            settings.pages.extend(machine_pages);
            settings.machine = Some(machine.0.clone());
            settings.machine_name = name;
            settings.pages.insert(Page::Engine, engine.clone().into());
            settings.pages.insert(Page::Chats, archives.clone().into());
            settings
                .pages
                .insert(Page::Permissions, permissions.clone().into());
            settings
        });
        let subscriptions = vec![
            cx.observe(&routines, |this, _, cx| {
                this.settings.update(cx, |_, cx| cx.notify());
            }),
            cx.subscribe(&settings, |_, _, event: &SettingsEvent, cx| {
                cx.emit(SessionEvent::from(event));
                cx.notify();
            }),
            cx.subscribe(&engine, |this, _, event: &EngineEvent, cx| {
                this.engine_event(event.clone(), cx)
            }),
            cx.subscribe(&archives, |this, _, event: &ArchiveEvent, cx| {
                this.archive_event(event.clone(), cx)
            }),
            cx.subscribe(
                &permissions,
                |_, _, _: &super::permissions::OpenFullDiskAccess, cx| {
                    cx.emit(SessionEvent::System(SettingsEvent::OpenFullDiskAccess))
                },
            ),
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe(&machines, |this, _, cx| {
                this.sync_archive_online(cx);
            }),
            cx.observe(&engine, |_, _, cx| cx.notify()),
        ];
        let mut session = Self {
            settings,
            engine,
            routines,
            archives,
            permissions,
            machine,
            machines,
            feeds: Vec::new(),
            _subscriptions: subscriptions,
            archive_feeds: Vec::new(),
            archive_projects: Default::default(),
            archive_generation: 0,
            machine_settings: Default::default(),
            permissions_feed: None,
            settings_epoch: 0,
            backup_save: None,
            backup_queued: None,
        };
        session.watch_settings(cx);
        session.sync_archive_online(cx);
        session.retry_permissions(cx);
        session.read_models(cx);
        session
    }

    pub fn retry_permissions(&mut self, cx: &mut Context<Self>) {
        self.permissions_feed = None;
        let machines = self.machines.clone();
        let machine = self.machine.clone();
        let subscription = machines
            .read(cx)
            .subscribe::<BackendPermissionsTopic>(&machine, Default::default());
        match subscription {
            Ok(mut subscription) => {
                self.permissions_feed = Some(cx.spawn(async move |this, cx| {
                    while let Some(step) = subscription.next().await {
                        if this
                            .update(cx, |this, cx| {
                                this.permissions.update(cx, |permissions, cx| {
                                    match step {
                                        Ok(
                                            Step::Snapshot { data, .. } | Step::Event { data, .. },
                                        ) => {
                                            permissions.report = Some(data);
                                            permissions.error = None;
                                        }
                                        Ok(Step::End { reason, .. })
                                            if !matches!(
                                                reason.as_str(),
                                                "unsubscribed" | "environment_offline"
                                            ) =>
                                        {
                                            permissions.error = Some(format!(
                                                "Permissions unavailable ({})",
                                                reason.as_str()
                                            ));
                                        }
                                        Err(error) => permissions.error = Some(error.to_string()),
                                        _ => {}
                                    }
                                    cx.notify();
                                })
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
            }
            Err(error) => self.permissions.update(cx, |permissions, cx| {
                permissions.error = Some(error.to_string());
                cx.notify();
            }),
        }
    }

    fn read_models(&self, cx: &mut Context<Self>) {
        let task = self.machines.read(cx).request::<ModelsList>(
            &self.machine,
            ModelsListParams::default(),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.engine.update(cx, |engine, cx| {
                    engine.catalog_loaded = true;
                    match result {
                        Ok(catalog) => {
                            engine.catalog = catalog;
                            engine.catalog_error = None;
                        }
                        Err(error) => engine.catalog_error = Some(error.to_string()),
                    }
                    cx.notify();
                });
                this.sync_harnesses(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn error(&self, message: String, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.error = Some(message);
            cx.notify();
        });
    }

    fn watch<T: Topic<Snapshot = V, Event = V>, V: 'static>(
        &mut self,
        params: T::Params,
        receive: impl Fn(&mut Self, V, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let machine = self.machine.clone();
        if let Some(task) = self.feed::<T, V>(&machine, true, params, receive, cx) {
            self.feeds.push(task);
        }
    }

    fn feed<T: Topic<Snapshot = V, Event = V>, V: 'static>(
        &mut self,
        machine: &MachineId,
        engine: bool,
        params: T::Params,
        receive: impl Fn(&mut Self, V, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let topic = if engine { T::NAME } else { "" };
        let subscription = self.machines.read(cx).subscribe::<T>(machine, params);
        let mut subscription = match subscription {
            Ok(subscription) => subscription,
            Err(error) => {
                self.subscription_error(topic, error.to_string(), cx);
                return None;
            }
        };
        Some(cx.spawn(async move |this, cx| {
            while let Some(step) = subscription.next().await {
                if this
                    .update(cx, |this, cx| {
                        match step {
                            Ok(Step::Snapshot { data, .. } | Step::Event { data, .. }) => {
                                if topic == SettingsTopic::NAME {
                                    this.engine.update(cx, |engine, cx| {
                                        engine.settings_loaded = true;
                                        engine.settings_error = None;
                                        cx.notify();
                                    });
                                }
                                receive(this, data, cx)
                            }
                            Ok(Step::End { reason, .. }) => this.subscription_error(
                                topic,
                                format!("{} ended: {}", T::NAME, reason.as_str()),
                                cx,
                            ),
                            Err(error) => this.subscription_error(topic, error.to_string(), cx),
                            _ => {}
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }))
    }

    fn watch_settings(&mut self, cx: &mut Context<Self>) {
        self.archive_after_read(super::archives::AfterRead::Loading, cx);
        self.watch::<SettingsTopic, SettingsState>(
            SettingsTopicParams {},
            |this, state, cx| {
                this.settings_epoch += 1;
                this.machine_settings.snapshot(&state);
                this.apply_machine_settings(cx);
                this.archive_after_read(super::archives::AfterRead::Ready, cx);
            },
            cx,
        );
    }

    fn apply_machine_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.machine_settings.values().daemon;
        let backups = self
            .backup_save
            .as_ref()
            .filter(|save| save.base_epoch == self.settings_epoch)
            .map_or_else(
                || settings.models_fallbacks.clone(),
                |save| save.next.clone(),
            );
        self.engine.update(cx, |engine, cx| {
            engine.backups = backups;
            cx.notify();
        });
        self.archives.update(cx, |archives, cx| {
            archives.days = settings.sessions_auto_archive_days_minibot;
            cx.notify();
        });
        self.sync_harnesses(cx);
    }

    fn subscription_error(&self, topic: &str, message: String, cx: &mut Context<Self>) {
        if topic == SettingsTopic::NAME {
            self.archive_after_read(super::archives::AfterRead::Failed(message.clone()), cx);
            self.engine.update(cx, |engine, cx| {
                engine.settings_error = Some(message.clone());
                cx.notify();
            });
        }
        self.error(message, cx);
    }

    fn sync_harnesses(&self, cx: &mut Context<Self>) {
        let harnesses = minicode_minibot_logic::rules::agent_options::agent_options(
            &self.machine_settings.values().daemon,
            &self.engine.read(cx).catalog,
        )
        .harnesses;
        self.engine.update(cx, |engine, cx| {
            if engine.harnesses != harnesses {
                engine.harnesses = harnesses;
                cx.notify();
            }
        });
    }

    fn archive_event(&mut self, event: ArchiveEvent, cx: &mut Context<Self>) {
        match event {
            ArchiveEvent::After { machine, days } if machine == self.machine => {
                self.save_archive_after(days, cx)
            }
            ArchiveEvent::After { .. } => {
                self.error("Archive setting belongs to a different machine".into(), cx)
            }
            ArchiveEvent::RetryAfter => self.watch_settings(cx),
            ArchiveEvent::Restore(chat) => self.restore_archived(chat, cx),
            ArchiveEvent::Delete(chats) => {
                for chat in chats {
                    self.delete_archived(chat, cx);
                }
            }
            ArchiveEvent::Retry { key, command_id } => self.retry_archived(key, command_id, cx),
        }
    }

    pub fn set_machines(&mut self, machines: Vec<(MachineId, String)>, cx: &mut Context<Self>) {
        let groups = machines
            .iter()
            .map(|(machine, name)| ArchiveGroup::new(machine.clone(), name.clone()))
            .collect();
        self.archives.update(cx, |archives, cx| {
            archives.groups = groups;
            archives.chats.clear();
            cx.notify();
        });
    }

    pub fn refresh_archives(&mut self, cx: &mut Context<Self>) {
        self.archive_generation += 1;
        self.archive_feeds.clear();
        self.archive_projects.clear();
        let generation = self.archive_generation;
        let machines: Vec<MachineId> = self.archives.update(cx, |archives, cx| {
            archives.chats.clear();
            for group in &mut archives.groups {
                group.restart();
            }
            cx.notify();
            archives
                .groups
                .iter()
                .map(|group| group.machine.clone())
                .collect()
        });
        for machine in machines {
            self.read_archives(machine, generation, cx);
        }
    }

    fn archive_group(
        &self,
        machine: &MachineId,
        change: impl FnOnce(&mut ArchiveGroup),
        cx: &mut Context<Self>,
    ) {
        self.archives.update(cx, |archives, cx| {
            if let Some(group) = archives.group_mut(machine) {
                change(group);
                cx.notify();
            }
        });
    }

    fn archive_row(
        &self,
        machine: &MachineId,
        row: minicode_connection::minicode_protocol::sessions::HostSessionSummary,
        cx: &mut Context<Self>,
    ) {
        let kept = archived_side_chats(std::slice::from_ref(&row)).len() == 1;
        self.archives.update(cx, |archives, cx| {
            archives
                .chats
                .retain(|chat| chat.machine != *machine || chat.session_id != row.id);
            if kept {
                archives.chats.push(ArchivedChat {
                    machine: machine.clone(),
                    project_id: row.project_id,
                    session_id: row.id,
                    title: row.title,
                    fresh: true,
                    updated_at: row.updated_at,
                });
            }
            archives
                .chats
                .sort_by_key(|chat| std::cmp::Reverse(chat.updated_at));
            cx.notify();
        });
    }

    fn engine_event(&mut self, event: EngineEvent, cx: &mut Context<Self>) {
        match event {
            EngineEvent::Backups(backups) => self.save_backups(backups, cx),
            event => cx.emit(SessionEvent::Agent(event)),
        }
    }
}

impl Render for SettingsSession {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().child(self.settings.clone())
    }
}
