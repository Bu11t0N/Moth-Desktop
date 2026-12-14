//! The JSON editor operates on a projection, never on a serialized Profile.
//! Credentials, Reality identifiers, transport paths and native options stay private.
use crate::{share_link, Library, Profile, Tls, Transport};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "invalidServerEdit";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ServerEdit {
    name: String,
    host: String,
    port: u16,
    security: SecurityEdit,
    transport: TransportEdit,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "camelCase")]
enum SecurityEdit {
    None {},
    Tls { sni: String, alpn: Vec<String> },
    Reality { sni: String },
}

#[derive(Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum TransportEdit {
    Tcp {},
    HttpUpgrade {
        new_path: Option<String>,
    },
    Ws {
        new_path: Option<String>,
    },
    Xhttp {
        new_path: Option<String>,
        mode: String,
    },
    Grpc {
        new_service_name: Option<String>,
    },
}

fn valid_host(value: &str) -> bool {
    if value.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    value.len() <= 253
        && value.trim_end_matches('.').split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && !value.ends_with("..")
}

fn change_name(profile: &mut Profile, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 160 || name.chars().any(char::is_control) {
        return Err(INVALID);
    }
    profile.name = name.to_owned();
    Ok(())
}

impl Profile {
    pub fn edit_template(&self) -> Result<String> {
        let security = match &self.tls {
            Tls::None => SecurityEdit::None {},
            Tls::Tls {
                server_name, alpn, ..
            } => SecurityEdit::Tls {
                sni: server_name.clone(),
                alpn: alpn.clone(),
            },
            Tls::Reality { server_name, .. } => SecurityEdit::Reality {
                sni: server_name.clone(),
            },
        };
        let transport = match &self.transport {
            Transport::Tcp => TransportEdit::Tcp {},
            Transport::HttpUpgrade { .. } => TransportEdit::HttpUpgrade { new_path: None },
            Transport::Ws { .. } => TransportEdit::Ws { new_path: None },
            Transport::Grpc { .. } => TransportEdit::Grpc {
                new_service_name: None,
            },
            Transport::Xhttp { mode, .. } => TransportEdit::Xhttp {
                new_path: None,
                mode: mode.clone(),
            },
        };
        serde_json::to_string_pretty(&ServerEdit {
            name: self.name.clone(),
            host: self.host.clone(),
            port: self.port,
            security,
            transport,
        })
        .map_err(|_| INVALID)
    }

    fn apply_edit(&mut self, input: &str) -> Result<()> {
        if input.len() > 16_384 {
            return Err(INVALID);
        }
        let edit: ServerEdit = serde_json::from_str(input).map_err(|_| INVALID)?;
        if !valid_host(&edit.host) || edit.port == 0 {
            return Err(INVALID);
        }
        change_name(self, &edit.name)?;
        self.host = edit.host.to_ascii_lowercase();
        self.port = edit.port;
        match (&mut self.tls, edit.security) {
            (Tls::None, SecurityEdit::None {}) => {}
            (Tls::Reality { server_name, .. }, SecurityEdit::Reality { sni })
                if valid_host(&sni) =>
            {
                *server_name = sni;
            }
            (
                Tls::Tls {
                    server_name, alpn, ..
                },
                SecurityEdit::Tls {
                    sni,
                    alpn: protocols,
                },
            ) if valid_host(&sni)
                && protocols.len() <= 8
                && protocols.iter().all(|s| {
                    !s.is_empty()
                        && s.len() <= 255
                        && !s.contains(',')
                        && s.bytes().all(|b| b.is_ascii_graphic())
                }) =>
            {
                *server_name = sni;
                *alpn = protocols;
            }
            _ => return Err(INVALID),
        }
        let replace_path = |current: &mut String, path: Option<String>| -> Result<()> {
            if let Some(value) = path {
                if value.len() > 4096
                    || !value.starts_with('/')
                    || value.chars().any(char::is_control)
                {
                    return Err(INVALID);
                }
                *current = value;
            }
            Ok(())
        };
        match (&mut self.transport, edit.transport) {
            (Transport::Tcp, TransportEdit::Tcp {}) => {}
            (Transport::HttpUpgrade { path, .. }, TransportEdit::HttpUpgrade { new_path })
            | (Transport::Ws { path, .. }, TransportEdit::Ws { new_path }) => {
                replace_path(path, new_path)?
            }
            (
                Transport::Xhttp { path, mode, .. },
                TransportEdit::Xhttp {
                    new_path,
                    mode: value,
                },
            ) => {
                replace_path(path, new_path)?;
                *mode = value;
            }
            (Transport::Grpc { service_name, .. }, TransportEdit::Grpc { new_service_name }) => {
                if let Some(value) = new_service_name {
                    if value.len() > 1024 || value.chars().any(char::is_control) {
                        return Err(INVALID);
                    }
                    *service_name = value;
                }
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }
}

impl Library {
    /// An independent copy may intentionally have identical endpoint parameters.
    /// This is distinct from deduplication during bulk import.
    pub fn change_server(&mut self, id: Uuid, edit: ServerChange<'_>) -> Result<()> {
        let index = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or("serverMissing")?;
        let mut p = self.profiles[index].clone();
        let duplicate = matches!(edit, ServerChange::Duplicate(_));
        if duplicate {
            if self.profiles.len() >= 1000 {
                return Err("serverLimit");
            }
            p.id = Uuid::new_v4();
        } else if self.subscriptions.iter().any(|s| s.profiles.contains(&id))
            || self.archived.contains(&id)
        {
            return Err("copyRequired");
        }
        match edit {
            ServerChange::Rename(name) => change_name(&mut p, name)?,
            ServerChange::Edit(input) | ServerChange::Duplicate(input) => p.apply_edit(input)?,
        }
        // Check the supported protocol combination and lossless URI conversion.
        share_link(&p).map_err(|_| INVALID)?;
        if duplicate {
            self.profiles.push(p);
        } else {
            self.profiles[index] = p;
        }
        Ok(())
    }
}

pub enum ServerChange<'a> {
    Rename(&'a str),
    Edit(&'a str),
    Duplicate(&'a str),
}
