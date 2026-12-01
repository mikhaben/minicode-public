use super::*;

impl PaletteSearch {
    pub fn candidates(&self, commands: bool) -> Vec<Row> {
        if commands {
            return vec![Row {
                label: "Reload Minicode".into(),
                detail: String::new(),
                target: Picked::Command("View: Reload".into()),
                icon: PaletteIcon::Glyph(minicode_ui::icon::HugeIcon::RefreshCw.into()),
            }];
        }
        let mut rows = Vec::new();
        rows.extend(
            self.sessions
                .iter()
                .filter(|session| !session.archived)
                .map(|session| Row {
                    label: session.title.clone(),
                    detail: session.cwd.clone(),
                    target: Picked::Session {
                        project_id: session.project_id.clone(),
                        session_id: session.id.clone(),
                    },
                    icon: PaletteIcon::Harness(session.harness),
                }),
        );
        rows.extend(self.files.iter().map(|relative| Row {
            label: relative.rsplit('/').next().unwrap_or(relative).into(),
            detail: relative.clone(),
            target: Picked::File {
                path: format!("{}/{relative}", self.cwd.trim_end_matches('/')),
                line: None,
                column: None,
            },
            icon: PaletteIcon::File(relative.clone().into()),
        }));
        rows.extend(
            self.projects
                .iter()
                .filter(|project| !project.archived && !project.unlisted)
                .map(|project| Row {
                    label: project.label.as_ref().unwrap_or(&project.name).clone(),
                    detail: project.cwd.clone(),
                    target: Picked::Project(project.id.clone()),
                    icon: PaletteIcon::Glyph(minicode_ui::icon::HugeIcon::Folder.into()),
                }),
        );
        if let Some(content) = &self.content {
            rows.extend(content.matches.iter().map(|hit| Row {
                label: hit.preview.clone(),
                detail: format!("{}:{}", hit.relative, hit.line),
                target: Picked::File {
                    path: hit.path.clone(),
                    line: Some(hit.line),
                    column: Some(hit.column),
                },
                icon: PaletteIcon::File(hit.path.clone().into()),
            }));
        }
        rows
    }
}

pub fn recency_bonus(updated_at: i64, now: i64) -> i64 {
    if updated_at <= 0 {
        return 0;
    }
    let age = now.saturating_sub(updated_at).max(0) as f64;
    let week = 7. * 24. * 60. * 60. * 1000.;
    (24. * (1. - age.min(week) / week)).round() as i64
}
