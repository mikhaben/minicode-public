use std::process::ExitCode;

use jiff::Timestamp;
use minicode_client::{Client, ClientOptions};
use minicode_kernel::clock::ZoneSource;
use minicode_kernel::testing;
use minicode_protocol::auth::{
    AuthDevicesList, AuthDevicesRevoke, AuthPairingCreate, DeviceRevokeParams, PairingCreateParams,
    PairingQr,
};
use qrcode::types::QrError;
use qrcode::{Color, QrCode, render::unicode::Dense1x2};

use super::cli::{CliError, DevicesCommand, Place, out, runtime};
use super::lifecycle::{cli_options, connect_once_as};

pub(crate) fn pair(place: &Place, base: String) -> Result<ExitCode, CliError> {
    runtime()?.block_on(async {
        let client = connect(place, "pair").await?;
        let result = client
            .call::<AuthPairingCreate>(PairingCreateParams {
                base: Some(base),
                tailscale: None,
            })
            .await
            .map_err(failed)?;
        let qr = link_qr(&result.link).map_err(failed)?;
        let expires = local_time(result.expires_at)?;
        out(&result.link);
        out(&qr.render::<Dense1x2>().build());
        out(&format!("expires {expires}"));
        Ok(ExitCode::SUCCESS)
    })
}

pub(crate) fn devices(place: &Place, command: DevicesCommand) -> Result<ExitCode, CliError> {
    runtime()?.block_on(async {
        let client = connect(place, "devices").await?;
        match command {
            DevicesCommand::List => {
                let result = client
                    .call::<AuthDevicesList>(minicode_protocol::backend::NoParams {})
                    .await
                    .map_err(failed)?;
                out("id  name  kind  created  last seen  expires");
                for device in result.devices {
                    out(&format!(
                        "{}  {}  {}  {}  {}  {}",
                        device.device_id,
                        device.name,
                        device.kind.as_str(),
                        local_time(device.created_at)?,
                        local_time(device.last_seen_at)?,
                        local_time(
                            device
                                .last_seen_at
                                .saturating_add(crate::auth::DEVICE_IDLE_MS)
                        )?
                    ));
                }
            }
            DevicesCommand::Revoke { id } => {
                client
                    .call::<AuthDevicesRevoke>(DeviceRevokeParams { device_id: id })
                    .await
                    .map_err(failed)?;
            }
        }
        Ok(ExitCode::SUCCESS)
    })
}

async fn connect(place: &Place, command: &str) -> Result<Client, CliError> {
    connect_as(place, cli_options(command)).await
}

pub(crate) async fn connect_as(place: &Place, options: ClientOptions) -> Result<Client, CliError> {
    let client = connect_once_as(&place.data, options)
        .await
        .map_err(failed)?;
    if client.welcome().namespace != place.namespace {
        return Err(CliError::Failed(
            "the daemon serves a different namespace".to_owned(),
        ));
    }
    Ok(client)
}

fn link_qr(link: &str) -> Result<QrCode, QrError> {
    QrCode::new(link.as_bytes())
}

pub(crate) fn pairing_qr(link: &str) -> Option<PairingQr> {
    let qr = match link_qr(link) {
        Ok(qr) => qr,
        Err(error) => {
            tracing::warn!(
                error_kind = %minicode_kernel::cause::variant("qr", &error),
                event = "auth.pairing_qr",
                bytes = link.len(),
                "the pairing link has no QR code: {error}"
            );
            return None;
        }
    };
    let modules = qr
        .to_colors()
        .into_iter()
        .map(|color| if color == Color::Dark { '1' } else { '0' })
        .collect();
    let size = u16::try_from(qr.width()).ok()?;
    Some(PairingQr { size, modules })
}

pub(crate) fn failed(error: impl std::fmt::Display) -> CliError {
    CliError::Failed(error.to_string())
}

pub(crate) fn local_time(ms: i64) -> Result<String, CliError> {
    let tz = if testing::test_mode() {
        Some("UTC".into())
    } else {
        std::env::var_os("TZ")
    };
    let zone = minicode_automations::zone::HostZone::new(tz)
        .current()
        .map_err(failed)?;
    Ok(Timestamp::from_millisecond(ms)
        .map_err(failed)?
        .to_zoned(zone)
        .strftime("%Y-%m-%d %H:%M:%S %:z")
        .to_string())
}
