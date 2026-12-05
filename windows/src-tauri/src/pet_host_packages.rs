//! Read only the exact RPM names reviewed by the addressed pet.
use crate::pet_config::system_access::{self, MAX_RPM_PACKAGES, rpm_package_name};
use serde::{Deserialize, Serialize};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

pub(crate) const OPERATION: &str = "system.inventory.observeRpmPackage";
const RPM_DB: &str = "/usr/lib/sysimage/rpm";
#[cfg(target_os = "linux")]
const WINDOW: Duration = Duration::from_secs(4);
#[cfg(target_os = "linux")]
const ENDED: &str = "A consulta RPM perdeu o prazo, a origem ou a concessão revista.";

pub(crate) fn operation_name<'a>(id: &str, version: u32, args: &'a serde_json::Value) -> Option<&'a str> {
    if id != OPERATION || version != 1 {
        return None;
    }
    let args = args.as_object().filter(|args| args.len() == 1)?;
    args.get("name").and_then(serde_json::Value::as_str).filter(|name| rpm_package_name(name))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    pet_id: String,
    grant_revision: String,
    packages: Vec<String>,
}

impl Input {
    fn valid(&self) -> bool {
        let mut unique = std::collections::BTreeSet::new();
        (1..=MAX_RPM_PACKAGES).contains(&self.packages.len())
            && crate::pet_inference::revision_key(&self.grant_revision)
            && self.packages.iter().all(|name| rpm_package_name(name) && unique.insert(name))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstalledRpm {
    epoch: u32,
    version: String,
    release: String,
    architecture: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "status", deny_unknown_fields)]
enum Outcome {
    Observed { versions: Vec<InstalledRpm>, sha256: String },
    Unavailable,
    InvalidData,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageObservation {
    name: String,
    outcome: Outcome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    schema_version: u32,
    kind: crate::pet_host_inventory::Kind,
    pet_id: String,
    grant_revision: String,
    host: crate::pet_health::task::Host,
    source: String,
    source_path: String,
    sample_started_at: u64,
    observed_at: u64,
    complete: bool,
    packages: Vec<PackageObservation>,
    management: String,
    desired_state: String,
    inference_used: bool,
}

#[cfg(target_os = "linux")]
const OUTPUT_LIMIT: usize = 4096;
const MAX_VERSIONS: usize = 16;

fn valid_field(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-' | b'~' | b'^'))
}

impl Snapshot {
    pub(crate) fn observed_at(&self) -> u64 { self.observed_at }
    pub(crate) fn started_at(&self) -> u64 { self.sample_started_at }
    pub(crate) fn complete(&self) -> bool { self.complete }

    pub(crate) fn observes(&self, name: &str) -> bool {
        self.packages.len() == 1 && self.packages[0].name == name
    }

    pub(crate) fn matches(&self, binding: &crate::pet_host_inventory::Binding) -> bool {
        binding.rpm_package.as_deref().is_some_and(|name| self.observes(name))
            && self.kind == binding.kind && self.pet_id == binding.pet_id
            && self.grant_revision == binding.grant_revision && self.host == binding.host
    }

    pub(crate) fn valid(&self) -> bool {
        let mut names = std::collections::BTreeSet::new();
        self.schema_version == 1 && self.kind == crate::pet_host_inventory::Kind::SystemRpmInventory
            && crate::pet_config::blueprint(&self.pet_id).is_some()
            && crate::pet_inference::revision_key(&self.grant_revision) && self.host.valid()
            && self.source == "rpmdb" && self.source_path == RPM_DB
            && self.sample_started_at > 0 && self.sample_started_at <= self.observed_at
            && self.observed_at <= 8_640_000_000_000_000
            && self.management == "externalObserved" && self.desired_state == "unknownNotCompared"
            && !self.inference_used && (1..=MAX_RPM_PACKAGES).contains(&self.packages.len())
            && self.complete == self.packages.iter().all(|row| matches!(row.outcome, Outcome::Observed { .. }))
            && self.packages.iter().all(|row| {
                rpm_package_name(&row.name) && names.insert(&row.name) && match &row.outcome {
                    Outcome::Observed { versions, sha256 } => {
                        sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                            && (1..=MAX_VERSIONS).contains(&versions.len())
                            && versions.iter().all(|v| valid_field(&v.version) && valid_field(&v.release) && valid_field(&v.architecture))
                    }
                    Outcome::Unavailable | Outcome::InvalidData => true,
                }
            })
    }
}

#[cfg(target_os = "linux")]
fn read_versions(name: &str, bytes: &[u8]) -> Option<Vec<InstalledRpm>> {
    let output = std::str::from_utf8(bytes).ok()?;
    if bytes.len() > OUTPUT_LIMIT || !output.ends_with('\n') {
        return None;
    }
    let mut versions = Vec::new();
    for line in output.split_terminator('\n') {
        let mut fields = line.split('\t');
        let (observed, epoch, version, release, architecture) =
            (fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        if observed != name || fields.next().is_some() || versions.len() >= MAX_VERSIONS
            || !epoch.bytes().all(|b| b.is_ascii_digit())
            || !valid_field(version) || !valid_field(release) || !valid_field(architecture)
        {
            return None;
        }
        versions.push(InstalledRpm {
            epoch: epoch.parse().ok()?, version: version.into(), release: release.into(), architecture: architecture.into(),
        });
    }
    (!versions.is_empty()).then_some(versions)
}

#[cfg(target_os = "linux")]
fn collect(
    pet: String, revision: String, host: crate::pet_health::task::Host, names: Vec<String>,
    deadline: Instant, current: &dyn Fn() -> bool,
) -> Result<Snapshot, String> {
    use crate::pet_helper::{Lane, Session};
    let sample_started_at = crate::assistant_memory::now();
    let mut packages = Vec::with_capacity(names.len());
    for name in names {
        if !current() { return Err(ENDED.into()); }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let bytes = Session::acquire(Lane::InventoryRead, remaining)?.run_sync_input(
            query(&name), None, OUTPUT_LIMIT, remaining, || Ok(()), current,
        );
        let outcome = match bytes {
            Ok(bytes) => match read_versions(&name, &bytes) {
                Some(versions) => Outcome::Observed {
                    versions,
                    sha256: ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref().iter()
                        .map(|b| format!("{b:02x}")).collect(),
                },
                None => Outcome::InvalidData,
            },
            Err(_) => Outcome::Unavailable,
        };
        packages.push(PackageObservation { name, outcome });
    }
    let snapshot = Snapshot {
        schema_version: 1, kind: crate::pet_host_inventory::Kind::SystemRpmInventory,
        pet_id: pet, grant_revision: revision, host, source: "rpmdb".into(), source_path: RPM_DB.into(),
        sample_started_at, observed_at: crate::assistant_memory::now(),
        complete: packages.iter().all(|row| matches!(row.outcome, Outcome::Observed { .. })), packages,
        management: "externalObserved".into(), desired_state: "unknownNotCompared".into(), inference_used: false,
    };
    if !current() || !snapshot.valid() { return Err(ENDED.into()); }
    Ok(snapshot)
}

#[cfg(target_os = "linux")]
pub(crate) fn sample(binding: &crate::pet_host_inventory::Binding, current: &dyn Fn() -> bool) -> Result<Snapshot, String> {
    let name = binding.rpm_package.as_ref().filter(|_| binding.valid()).ok_or(ENDED)?;
    let deadline = Instant::now() + WINDOW;
    let check = || Instant::now() < deadline && current()
        && crate::pet_health::task::Host::capture().is_ok_and(|host| host == binding.host);
    collect(binding.pet_id.clone(), binding.grant_revision.clone(), binding.host.clone(),
        vec![name.clone()], deadline, &check)
}

#[cfg(target_os = "linux")]
fn query(name: &str) -> std::process::Command {
    let args = ["--rcfile", "/usr/lib/rpm/rpmrc", "--macros", "/usr/lib/rpm/macros", "--noplugins",
        "--dbpath", RPM_DB, "--query", "--queryformat", "%{NAME}\\t%{EPOCHNUM}\\t%{VERSION}\\t%{RELEASE}\\t%{ARCH}\\n",
        "--", name].map(str::to_owned);
    let mut command = crate::pet_helper::command("/usr/bin/rpm", &args);
    command.env_clear().env("LC_ALL", "C").env("HOME", "/").current_dir("/");
    command
}

#[tauri::command]
pub async fn pet_host_rpm_packages(
    window: tauri::WebviewWindow, app: tauri::AppHandle, input: Input,
) -> Result<Snapshot, String> {
    if !input.valid() {
        return Err("Seleciona até oito nomes RPM distintos na concessão revista.".into());
    }
    system_access::addressed(&window, &app, &input.pet_id)?;
    #[cfg(not(target_os = "linux"))]
    return Err("A consulta RPM está disponível em Linux com a base de pacotes do sistema.".into());
    #[cfg(target_os = "linux")]
    {
        use crate::pet_health::task::Host;
        use std::sync::Arc;

        let frame = crate::settings::review::capture_window(&window).await.map_err(|_| "A gestão nativa terminou.")?;
        let capture = system_access::Captured::capture_rpm_packages(&input.pet_id, &input.grant_revision, &input.packages)?;
        let host = Host::capture()?;
        let original_host = host.clone();
        let pet = input.pet_id.clone();
        let deadline = Instant::now() + WINDOW;
        let current: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || {
            Instant::now() < deadline && frame.current() && system_access::addressed(&window, &app, &pet).is_ok()
                && capture.check().is_ok() && Host::capture().is_ok_and(|value| value == original_host)
        });
        let worker_current = current.clone();
        let worker = tauri::async_runtime::spawn_blocking(move || {
            collect(input.pet_id, input.grant_revision, host, input.packages, deadline, worker_current.as_ref())
        });
        let snapshot = tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), worker).await
            .map_err(|_| ENDED)?.map_err(|_| "A consulta RPM terminou sem confirmação.")??;
        if !current() { return Err(ENDED.into()); }
        Ok(snapshot)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn rpm_inventory_accepts_exact_names_and_multiple_installed_architectures() {
        let versions = read_versions("fixture", b"fixture\t0\t1.2~rc1\t4.fc44\tx86_64\nfixture\t1\t1.3\t1.fc44\ti686\n").unwrap();
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[1].epoch, 1);
        assert_eq!(versions[1].architecture, "i686");
        for invalid in [b"other\t0\t1\t2\tx86_64\n".as_slice(), b"fixture\t-1\t1\t2\tx86_64\n",
            b"fixture\t0\t1\t2\tx86_64", b"fixture\t0\t1\t2\tx86_64\tother\n", b"", b"\n"] {
            assert!(read_versions("fixture", invalid).is_none());
        }
        assert!(read_versions("fixture", &b"fixture\t0\t1\t2\tx86_64\n".repeat(17)).is_none());
    }

    #[test]
    fn rpm_inventory_rejects_options_paths_duplicates_and_oversized_scopes() {
        let valid = |packages: Vec<String>| Input {
            pet_id: "agent_system_guardian".into(), grant_revision: "a".repeat(32), packages,
        }.valid();
        assert!(valid(vec!["python3.14-libs".into(), "libstdc++".into()]));
        for name in ["", "--all", "/etc/passwd", "abc*", "abc def", "%{NAME}"] {
            assert!(!valid(vec![name.into()]));
        }
        assert!(!valid(vec!["fixture".into(); 2]));
        assert!(!valid((0..9).map(|i| format!("fixture{i}")).collect()));
    }

    #[test]
    fn rpm_inventory_receipt_round_trips_only_bounded_scope_and_explicit_coverage() {
        use crate::pet_host_inventory::{Binding, Kind};
        let host = crate::pet_health::task::Host {
            boot_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(), pid_namespace: 1, mount_namespace: 2,
        };
        let binding = Binding { schema_version: 1, kind: Kind::SystemRpmInventory,
            pet_id: "agent_system_guardian".into(), grant_revision: "a".repeat(32), host: host.clone(),
            rpm_package: Some("fixture".into()) };
        let mut value = serde_json::json!({
            "schemaVersion":1,"kind":"systemRpmInventory","petId":binding.pet_id,
            "grantRevision":binding.grant_revision,"host":host,"source":"rpmdb","sourcePath":RPM_DB,
            "sampleStartedAt":100,"observedAt":120,"complete":false,
            "packages":[{"name":"fixture","outcome":{"status":"unavailable"}}],
            "management":"externalObserved","desiredState":"unknownNotCompared","inferenceUsed":false,
        });
        let unavailable: Snapshot = serde_json::from_value(value.clone()).unwrap();
        assert!(unavailable.valid() && unavailable.matches(&binding) && !unavailable.complete());
        value["complete"] = serde_json::json!(true);
        assert!(!serde_json::from_value::<Snapshot>(value.clone()).unwrap().valid());
        value["packages"][0]["outcome"] = serde_json::json!({"status":"observed","sha256":"a".repeat(64),
            "versions":[{"epoch":0,"version":"1.2~rc1","release":"4.fc44","architecture":"x86_64"}]});
        let observed: Snapshot = serde_json::from_value(value.clone()).unwrap();
        assert!(observed.valid() && observed.matches(&binding) && observed.complete());
        assert_eq!(serde_json::to_value(observed).unwrap(), value);
        value["packages"][0]["name"] = serde_json::json!("other");
        assert!(!serde_json::from_value::<Snapshot>(value.clone()).unwrap().matches(&binding));
        value["packages"][0]["outcome"]["versions"][0]["architecture"] = serde_json::json!("x86_64\nx");
        assert!(!serde_json::from_value::<Snapshot>(value).unwrap().valid());
    }
}
