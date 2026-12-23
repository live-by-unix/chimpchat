//! `chimpchat --doctor` diagnostics.

use crate::config::{self, ChimpConfig};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pass,
    Warn,
    Fail,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Warn => "WARN",
            Status::Fail => "FAIL",
        }
    }
}

pub struct Check {
    name: String,
    status: Status,
    detail: String,
}

pub struct DoctorReport {
    pub checks: Vec<Check>,
}

impl DoctorReport {
    pub fn print(&self) {
        println!("ChimpChat diagnostics");
        println!("=====================");
        for c in &self.checks {
            println!("[{}] {:<38} {}", c.status.label(), c.name, c.detail);
        }
        let fails = self
            .checks
            .iter()
            .filter(|c| c.status == Status::Fail)
            .count();
        let warns = self
            .checks
            .iter()
            .filter(|c| c.status == Status::Warn)
            .count();
        println!("---------------------");
        println!("{} check(s) failed, {} warning(s)", fails, warns);
        if fails > 0 {
            std::process::exit(1);
        }
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("ChimpChat diagnostics\n=====================\n");
        for c in &self.checks {
            s.push_str(&format!(
                "[{}] {:<38} {}\n",
                c.status.label(),
                c.name,
                c.detail
            ));
        }
        s
    }
}

/// Run all diagnostics. `network` controls whether live API checks run
/// (kept off inside the TUI for speed).
pub async fn run_doctor(
    cfg: &ChimpConfig,
    config_path: &Path,
    ephemeral: bool,
    network: bool,
) -> DoctorReport {
    let mut checks = Vec::new();

    // Version / platform.
    checks.push(Check {
        name: "application version".into(),
        status: Status::Pass,
        detail: crate::VERSION.to_string(),
    });
    checks.push(Check {
        name: "platform".into(),
        status: Status::Pass,
        detail: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    });

    // Config file.
    if ephemeral {
        checks.push(Check {
            name: "config file".into(),
            status: Status::Warn,
            detail: "--ignorecfg active; using ephemeral defaults".into(),
        });
    } else if config_path.exists() {
        checks.push(Check {
            name: "config file".into(),
            status: Status::Pass,
            detail: format!("{} (v{})", config_path.display(), cfg.version),
        });
    } else {
        checks.push(Check {
            name: "config file".into(),
            status: Status::Warn,
            detail: format!("{} not found; defaults in use", config_path.display()),
        });
    }

    // Config validity.
    checks.push(Check {
        name: "config validity".into(),
        status: if cfg.validate().is_ok() {
            Status::Pass
        } else {
            Status::Fail
        },
        detail: match cfg.validate() {
            Ok(()) => "schema valid".into(),
            Err(e) => e.to_string(),
        },
    });

    // Credential store.
    let cred_ok = crate::credentials::keyring_probe();
    checks.push(Check {
        name: "credential store".into(),
        status: if cred_ok { Status::Pass } else { Status::Warn },
        detail: if cred_ok {
            "OS credential store reachable".into()
        } else {
            "OS credential store unavailable; env vars or protected file fallback required".into()
        },
    });

    // Providers / models.
    if cfg.providers.is_empty() {
        checks.push(Check {
            name: "providers".into(),
            status: Status::Warn,
            detail: "no providers configured".into(),
        });
    } else {
        for p in &cfg.providers {
            let has_cred = !p.env_vars.is_empty()
                || p.credential.is_some()
                || std::env::var("OPENAI_API_KEY").is_ok()
                || std::env::var("ANTHROPIC_API_KEY").is_ok()
                || std::env::var("GEMINI_API_KEY").is_ok()
                || std::env::var("GOOGLE_API_KEY").is_ok();
            checks.push(Check {
                name: format!("provider '{}'", p.name),
                status: if has_cred { Status::Pass } else { Status::Warn },
                detail: format!(
                    "{} {} — {}",
                    p.kind.label(),
                    p.resolved_base_url(),
                    if has_cred {
                        "credential reference present"
                    } else {
                        "no credential configured"
                    }
                ),
            });
        }
    }
    if cfg.models.is_empty() {
        checks.push(Check {
            name: "models".into(),
            status: Status::Warn,
            detail: "no models configured".into(),
        });
    } else {
        checks.push(Check {
            name: "models".into(),
            status: Status::Pass,
            detail: format!("{} model(s) configured", cfg.models.len()),
        });
    }

    // Directories.
    for (name, dir) in [
        ("config dir", config::config_dir()),
        (
            "conversations dir",
            config::config_dir().join("conversations"),
        ),
    ] {
        let writable = dir.exists()
            && std::fs::metadata(&dir)
                .map(|m| !m.permissions().readonly())
                .unwrap_or(false)
            || std::fs::create_dir_all(&dir).is_ok();
        checks.push(Check {
            name: name.into(),
            status: if writable { Status::Pass } else { Status::Fail },
            detail: dir.display().to_string(),
        });
    }

    // Network (optional).
    if network {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build();
        if let Ok(c) = client {
            match c.get("https://api.github.com").send().await {
                Ok(r) if r.status().is_success() => checks.push(Check {
                    name: "network connectivity".into(),
                    status: Status::Pass,
                    detail: "reachable".into(),
                }),
                Ok(r) => checks.push(Check {
                    name: "network connectivity".into(),
                    status: Status::Warn,
                    detail: format!("HTTP {}", r.status()),
                }),
                Err(e) => checks.push(Check {
                    name: "network connectivity".into(),
                    status: Status::Fail,
                    detail: e.to_string(),
                }),
            }
        }
    }

    // Firecrawl.
    if let Some(fc) = &cfg.firecrawl {
        let key_set = fc.api_key_credential.is_some()
            || !fc.env_vars.is_empty()
            || std::env::var("FIRECRAWL_API_KEY").is_ok();
        checks.push(Check {
            name: "firecrawl".into(),
            status: if key_set { Status::Pass } else { Status::Warn },
            detail: if key_set {
                format!("configured ({})", fc.resolved_base_url())
            } else {
                "configured but no API key found".into()
            },
        });
    } else {
        checks.push(Check {
            name: "firecrawl".into(),
            status: Status::Pass,
            detail: "not configured (optional)".into(),
        });
    }

    DoctorReport { checks }
}

/// Synchronous text report for /doctor inside the TUI.
pub fn run_doctor_text(
    cfg: &ChimpConfig,
    config_path: &Path,
    ephemeral: bool,
    network: bool,
) -> String {
    // Build a minimal runtime if needed.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    match rt {
        Ok(rt) => rt.block_on(async {
            run_doctor(cfg, config_path, ephemeral, network)
                .await
                .to_text()
        }),
        Err(_) => "could not initialize runtime for diagnostics".to_string(),
    }
}
