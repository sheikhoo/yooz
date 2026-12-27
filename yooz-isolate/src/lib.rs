//! Apply operating-system isolation to a child JVM.
//!
//! Windows uses Job Objects. Linux uses credential switching, core-dump
//! limits, and cgroup v2 when those controls are requested. A required
//! control that cannot be applied fails closed. Reported flags are true
//! only when the operating system applied that control.
//!
//! This crate contains the platform FFI required for Job Objects and
//! `pre_exec`. Workspace crates keep `unsafe_code = forbid`.

use std::path::Path;

use tokio::process::{Child, Command};
use yooz_core::IsolationConfig;

/// Result of an isolation attempt. Flags are true only when the OS applied them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedIsolation {
    /// Isolation mode that was requested.
    pub mode: String,
    /// Windows Job Object assigned, or Linux cgroup/rlimit applied.
    pub process_limits: bool,
    /// Dedicated application identity applied.
    pub dedicated_user: bool,
    /// Environment was cleared of unrelated inherited variables.
    pub sanitized_environment: bool,
    /// Applied job or cgroup memory limit, if any.
    pub memory_bytes: Option<u64>,
    /// Human-readable summary that never claims an unapplied control.
    pub summary: String,
}

/// Platform handle kept alive for the child lifetime.
#[derive(Debug)]
pub struct IsolationGuard {
    #[cfg(windows)]
    job: Option<windows_job::JobHandle>,
}

impl IsolationGuard {
    /// Empty guard used when isolation is off.
    pub fn none() -> Self {
        Self {
            #[cfg(windows)]
            job: None,
        }
    }

    /// Query the live Windows job memory limit, if a job is attached.
    pub fn windows_job_memory_limit(&self) -> Option<u64> {
        #[cfg(windows)]
        {
            self.job
                .as_ref()
                .and_then(windows_job::JobHandle::memory_limit)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

/// Prepare a command before spawn. Fails closed when a required control cannot be set.
pub fn prepare_command(command: &mut Command, isolation: &IsolationConfig) -> Result<(), String> {
    if !isolation.required() {
        return Ok(());
    }
    ensure_heap_fits(command, isolation)?;
    sanitize_environment(command);
    #[cfg(unix)]
    apply_unix_pre_spawn(command, isolation)?;
    #[cfg(windows)]
    {
        if isolation.user.is_some() || isolation.group.is_some() || isolation.cgroup.is_some() {
            return Err(
                "isolation.user, isolation.group, and isolation.cgroup are not supported on Windows"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

/// Restrict a writable directory to the configured application identity.
pub fn prepare_writable_directory(path: &Path, isolation: &IsolationConfig) -> Result<(), String> {
    if !isolation.required() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        apply_unix_directory_owner(path, isolation)?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// Apply post-spawn limits. The returned guard must stay alive with the child.
pub fn attach_child(
    child: &Child,
    isolation: &IsolationConfig,
) -> Result<(IsolationGuard, AppliedIsolation), String> {
    if !isolation.required() {
        return Ok((
            IsolationGuard::none(),
            AppliedIsolation {
                mode: "off".to_owned(),
                process_limits: false,
                dedicated_user: false,
                sanitized_environment: false,
                memory_bytes: None,
                summary: "isolation is off; child uses the YOOZ account and inherited environment"
                    .to_owned(),
            },
        ));
    }

    #[cfg(windows)]
    {
        let handle = child
            .raw_handle()
            .ok_or_else(|| "child process handle is unavailable".to_owned())?;
        let job = windows_job::assign(handle as isize, isolation)?;
        let memory = isolation.memory_bytes;
        if let Some(expected) = memory {
            match job.memory_limit() {
                Some(applied) if applied == expected => {}
                Some(applied) => {
                    return Err(format!(
                        "job memory limit {applied} did not match requested {expected}"
                    ));
                }
                None => {
                    return Err("job memory limit was requested but was not applied".to_owned());
                }
            }
        }
        if !job.contains_process(handle as isize)? {
            return Err("child process was not assigned to the job object".to_owned());
        }
        let mut parts = vec!["windows job object applied with kill-on-close".to_owned()];
        if let Some(value) = memory {
            parts.push(format!("job_memory_bytes={value}"));
        }
        if let Some(cpu) = isolation.cpu_percent {
            parts.push(format!("cpu_percent={cpu}"));
        }
        parts.push("dedicated Windows accounts are not available".to_owned());
        Ok((
            IsolationGuard { job: Some(job) },
            AppliedIsolation {
                mode: "required".to_owned(),
                process_limits: true,
                dedicated_user: false,
                sanitized_environment: true,
                memory_bytes: memory,
                summary: parts.join("; "),
            },
        ))
    }

    #[cfg(unix)]
    {
        let pid = child
            .id()
            .ok_or_else(|| "child process did not report a pid".to_owned())?;
        apply_unix_post_spawn(pid, isolation)?;
        let process_limits = isolation.cgroup.is_some();
        Ok((
            IsolationGuard::none(),
            AppliedIsolation {
                mode: "required".to_owned(),
                process_limits,
                dedicated_user: isolation.user.is_some(),
                sanitized_environment: true,
                memory_bytes: if process_limits {
                    isolation.memory_bytes
                } else {
                    None
                },
                summary: unix_summary(isolation, process_limits),
            },
        ))
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = child;
        Err("process isolation is not supported on this operating system".to_owned())
    }
}

/// Reject a heap setting that cannot fit inside the process memory cap.
pub fn ensure_heap_fits_args(
    jvm_args: &[String],
    isolation: &IsolationConfig,
) -> Result<(), String> {
    let Some(limit) = isolation.memory_bytes.filter(|_| isolation.required()) else {
        return Ok(());
    };
    if let Some(heap) = parse_xmx(jvm_args) {
        if heap >= limit {
            return Err(format!(
                "isolation.memory_bytes ({limit}) must be larger than -Xmx ({heap}) because the limit covers total JVM process memory"
            ));
        }
    }
    Ok(())
}

fn ensure_heap_fits(command: &Command, isolation: &IsolationConfig) -> Result<(), String> {
    let args = command
        .as_std()
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    ensure_heap_fits_args(&args, isolation)
}

fn parse_xmx(args: &[String]) -> Option<u64> {
    for argument in args {
        let Some(value) = argument.strip_prefix("-Xmx") else {
            continue;
        };
        return parse_memory_size(value);
    }
    None
}

fn parse_memory_size(value: &str) -> Option<u64> {
    if value.is_empty() {
        return None;
    }
    let (digits, multiplier) = match value.as_bytes().last().copied() {
        Some(b'k' | b'K') => (&value[..value.len() - 1], 1024),
        Some(b'm' | b'M') => (&value[..value.len() - 1], 1024 * 1024),
        Some(b'g' | b'G') => (&value[..value.len() - 1], 1024 * 1024 * 1024),
        _ => (value, 1),
    };
    digits.parse::<u64>().ok()?.checked_mul(multiplier)
}

fn sanitize_environment(command: &mut Command) {
    let keep = [
        "PATH",
        "PATHEXT",
        "SystemRoot",
        "SYSTEMROOT",
        "SystemDrive",
        "windir",
        "TEMP",
        "TMP",
        "TMPDIR",
        "USERPROFILE",
        "HOME",
        "JAVA_HOME",
        "ComSpec",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "LANG",
        "LC_ALL",
    ];
    let preserved: Vec<(String, String)> = keep
        .iter()
        .filter_map(|key| {
            std::env::var(key)
                .ok()
                .map(|value| ((*key).to_owned(), value))
        })
        .collect();
    command.env_clear();
    for (key, value) in preserved {
        command.env(key, value);
    }
}

#[cfg(unix)]
fn apply_unix_pre_spawn(command: &mut Command, isolation: &IsolationConfig) -> Result<(), String> {
    use std::os::unix::process::CommandExt;

    if isolation.user.is_some() || isolation.group.is_some() {
        let uid = resolve_unix_id(isolation.user.as_deref(), true)?;
        let gid = resolve_unix_id(isolation.group.as_deref(), false)?;
        {
            let std_command = command.as_std_mut();
            if let Some(uid) = uid {
                std_command.uid(uid);
            }
            if let Some(gid) = gid {
                std_command.gid(gid);
            }
        }
    }
    unsafe {
        command.pre_exec(|| {
            rlimit::setrlimit(rlimit::Resource::CORE, 0, 0).map_err(|error| {
                std::io::Error::other(format!("failed to disable core dumps: {error}"))
            })?;
            Ok(())
        });
    }
    Ok(())
}

#[cfg(unix)]
fn apply_unix_directory_owner(path: &Path, isolation: &IsolationConfig) -> Result<(), String> {
    if isolation.user.is_none() && isolation.group.is_none() {
        return Ok(());
    }
    let uid = resolve_unix_id(isolation.user.as_deref(), true)?;
    let gid = resolve_unix_id(isolation.group.as_deref(), false)?;
    std::os::unix::fs::chown(path, uid, gid).map_err(|error| {
        format!(
            "failed to assign '{}' to the application identity: {error}",
            path.display()
        )
    })?;
    let permissions = std::os::unix::fs::PermissionsExt::from_mode(0o700);
    std::fs::set_permissions(path, permissions).map_err(|error| {
        format!(
            "failed to restrict permissions on '{}': {error}",
            path.display()
        )
    })?;
    Ok(())
}

#[cfg(unix)]
fn resolve_unix_id(name: Option<&str>, user: bool) -> Result<Option<u32>, String> {
    let Some(name) = name else {
        return Ok(None);
    };
    if let Ok(parsed) = name.parse::<u32>() {
        return Ok(Some(parsed));
    }
    let file = if user { "/etc/passwd" } else { "/etc/group" };
    let contents = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
    for line in contents.lines() {
        let mut parts = line.split(':');
        let entry = parts.next().unwrap_or_default();
        let _ = parts.next();
        let id = parts.next().unwrap_or_default();
        if entry == name {
            return id
                .parse::<u32>()
                .map(Some)
                .map_err(|_| format!("invalid id for '{name}'"));
        }
    }
    Err(format!("isolation identity '{name}' was not found"))
}

#[cfg(unix)]
fn apply_unix_post_spawn(pid: u32, isolation: &IsolationConfig) -> Result<(), String> {
    if let Some(cgroup) = isolation.cgroup.as_deref() {
        apply_cgroup(pid, cgroup, isolation)?;
        return Ok(());
    }
    if isolation.memory_bytes.is_some() || isolation.cpu_percent.is_some() {
        return Err(
            "isolation.memory_bytes and isolation.cpu_percent require isolation.cgroup on Linux"
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(unix)]
fn apply_cgroup(pid: u32, cgroup: &str, isolation: &IsolationConfig) -> Result<(), String> {
    let root = Path::new(cgroup);
    if !root.is_dir() {
        return Err(format!("cgroup '{cgroup}' is not a directory"));
    }
    if let Some(memory) = isolation.memory_bytes {
        std::fs::write(root.join("memory.max"), memory.to_string())
            .map_err(|error| format!("failed to write memory.max: {error}"))?;
        let applied = std::fs::read_to_string(root.join("memory.max"))
            .map_err(|error| format!("failed to read memory.max: {error}"))?;
        if applied.trim() != memory.to_string() {
            return Err(format!(
                "cgroup memory.max '{}' did not match requested {memory}",
                applied.trim()
            ));
        }
    }
    if let Some(cpu) = isolation.cpu_percent {
        let quota = u64::from(cpu) * 1000;
        let value = format!("{quota} 100000");
        std::fs::write(root.join("cpu.max"), &value)
            .map_err(|error| format!("failed to write cpu.max: {error}"))?;
        let applied = std::fs::read_to_string(root.join("cpu.max"))
            .map_err(|error| format!("failed to read cpu.max: {error}"))?;
        if applied.trim() != value {
            return Err(format!(
                "cgroup cpu.max '{}' did not match requested {value}",
                applied.trim()
            ));
        }
    }
    std::fs::write(root.join("cgroup.procs"), pid.to_string())
        .map_err(|error| format!("failed to attach pid to cgroup: {error}"))?;
    let members = std::fs::read_to_string(root.join("cgroup.procs"))
        .map_err(|error| format!("failed to read cgroup.procs: {error}"))?;
    if !members.lines().any(|line| line.trim() == pid.to_string()) {
        return Err("child pid was not present in the requested cgroup".to_owned());
    }
    Ok(())
}

#[cfg(unix)]
fn unix_summary(isolation: &IsolationConfig, process_limits: bool) -> String {
    format!(
        "linux isolation applied; user={}; cgroup={}; memory_bytes={:?}; process_limits={process_limits}; core dumps disabled",
        isolation.user.as_deref().unwrap_or("unchanged"),
        isolation.cgroup.as_deref().unwrap_or("none"),
        isolation.memory_bytes
    )
}

#[cfg(windows)]
mod windows_job {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
        JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
        JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_JOB_MEMORY,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    };
    use yooz_core::IsolationConfig;

    #[derive(Debug)]
    pub struct JobHandle(isize);

    impl JobHandle {
        fn handle(&self) -> HANDLE {
            HANDLE(self.0 as *mut _)
        }

        pub fn memory_limit(&self) -> Option<u64> {
            let mut info = empty_extended_limits();
            let queried = unsafe {
                QueryInformationJobObject(
                    Some(self.handle()),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_mut(&mut info).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    None,
                )
            };
            queried.ok()?;
            if info
                .BasicLimitInformation
                .LimitFlags
                .contains(JOB_OBJECT_LIMIT_JOB_MEMORY)
            {
                Some(info.JobMemoryLimit as u64)
            } else {
                None
            }
        }

        pub fn contains_process(&self, process: isize) -> Result<bool, String> {
            let mut result = BOOL(0);
            unsafe {
                IsProcessInJob(HANDLE(process as *mut _), Some(self.handle()), &mut result)
                    .map_err(|error| error.to_string())?;
            }
            Ok(result.as_bool())
        }
    }

    impl Drop for JobHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.handle());
            }
        }
    }

    pub fn assign(process: isize, isolation: &IsolationConfig) -> Result<JobHandle, String> {
        unsafe {
            let job = CreateJobObjectW(None, None).map_err(|error| error.to_string())?;
            let mut info = empty_extended_limits();
            info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Some(memory) = isolation.memory_bytes {
                info.BasicLimitInformation.LimitFlags |=
                    JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_JOB_MEMORY;
                info.ProcessMemoryLimit = memory as usize;
                info.JobMemoryLimit = memory as usize;
            }
            if let Err(error) = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) {
                let _ = CloseHandle(job);
                return Err(error.to_string());
            }
            if let Some(cpu) = isolation.cpu_percent {
                let mut rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                    ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE
                        | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
                    ..Default::default()
                };
                rate.Anonymous.CpuRate = u32::from(cpu) * 100;
                if let Err(error) = SetInformationJobObject(
                    job,
                    JobObjectCpuRateControlInformation,
                    std::ptr::from_ref(&rate).cast(),
                    std::mem::size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
                ) {
                    let _ = CloseHandle(job);
                    return Err(error.to_string());
                }
            }
            if let Err(error) = AssignProcessToJobObject(job, HANDLE(process as *mut _)) {
                let _ = CloseHandle(job);
                return Err(error.to_string());
            }
            Ok(JobHandle(job.0 as isize))
        }
    }

    fn empty_extended_limits() -> JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation:
                windows::Win32::System::JobObjects::JOBOBJECT_BASIC_LIMIT_INFORMATION::default(),
            IoInfo: windows::Win32::System::Threading::IO_COUNTERS::default(),
            ProcessMemoryLimit: 0,
            JobMemoryLimit: 0,
            PeakProcessMemoryUsed: 0,
            PeakJobMemoryUsed: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yooz_core::IsolationConfig;

    #[test]
    fn off_mode_does_not_claim_isolation() {
        let isolation = IsolationConfig::default();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let mut command = Command::new(if cfg!(windows) { "cmd" } else { "true" });
            if cfg!(windows) {
                command.args(["/C", "exit", "0"]);
            }
            let mut child = command.spawn().expect("spawn");
            let (_guard, applied) = attach_child(&child, &isolation).expect("off");
            let _ = child.wait().await;
            assert!(!applied.process_limits);
            assert!(!applied.dedicated_user);
            assert!(applied.summary.contains("isolation is off"));
        });
    }

    #[test]
    fn heap_must_fit_inside_process_memory_limit() {
        let isolation = IsolationConfig {
            mode: "required".to_owned(),
            memory_bytes: Some(256 * 1024 * 1024),
            cpu_percent: None,
            user: None,
            group: None,
            cgroup: None,
        };
        let error = ensure_heap_fits_args(&["-Xmx256m".to_owned()], &isolation).expect_err("heap");
        assert!(error.contains("total JVM process memory"));
        ensure_heap_fits_args(&["-Xmx128m".to_owned()], &isolation).expect("fits");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_job_object_applies_committed_memory_limit() {
        let isolation = IsolationConfig {
            mode: "required".to_owned(),
            memory_bytes: Some(512 * 1024 * 1024),
            cpu_percent: Some(80),
            user: None,
            group: None,
            cgroup: None,
        };
        let mut command = Command::new("cmd");
        command.args(["/C", "ping", "-n", "20", "127.0.0.1"]);
        prepare_command(&mut command, &isolation).expect("prepare");
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().expect("spawn");
        let (guard, applied) = attach_child(&child, &isolation).expect("job");
        assert!(applied.process_limits);
        assert!(!applied.dedicated_user);
        assert!(applied.sanitized_environment);
        assert_eq!(applied.memory_bytes, Some(512 * 1024 * 1024));
        assert_eq!(guard.windows_job_memory_limit(), Some(512 * 1024 * 1024));
        assert!(applied.summary.contains("windows job object applied"));
        let _ = child.kill().await;
        let _ = child.wait().await;
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_unix_identity_controls() {
        let isolation = IsolationConfig {
            mode: "required".to_owned(),
            memory_bytes: None,
            cpu_percent: None,
            user: Some("yooz-app".to_owned()),
            group: None,
            cgroup: None,
        };
        let mut command = Command::new("cmd");
        let error = prepare_command(&mut command, &isolation).expect_err("user");
        assert!(error.contains("not supported on Windows"));
    }
}
