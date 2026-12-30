//! Starts the Soloist program, without a console window and never outliving Nightjar.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Soloist's exit code for a build that is over 90 days old.
pub const EXPIRED: i32 = 10;

pub struct Process {
    child: Child,
    #[cfg(windows)]
    _job: job::Job,
}

impl Process {
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Ends it if it still runs. The exit code is `None` when it had to be ended.
    pub fn stop(mut self) -> Option<i32> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return status.code();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        None
    }
}

fn command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    command
}

pub fn start(exe: &Path, data_dir: &Path, cache_dir: &Path, volume: u8) -> io::Result<Process> {
    let child = command(exe)
        .args(["-n", "Nightjar", "-D"])
        .arg(data_dir)
        .arg("-C")
        .arg(cache_dir)
        .args(["-z", "200", "-i", &volume.to_string()])
        .args(["--integrator-name", "nightjar", "-w", "127.0.0.1:0"])
        .spawn()?;
    Process::guard(child)
}

/// Gives the key over stdin, so that it never shows up in a list of processes.
pub fn setup_key(exe: &Path, data_dir: &Path, key: &str) -> io::Result<Option<i32>> {
    let child = command(exe)
        .args(["setup-api-key", "-D"])
        .arg(data_dir)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut process = Process::guard(child)?;
    if let Some(mut stdin) = process.child.stdin.take() {
        // A program that ends early closes the pipe. Its exit code says more than this error.
        let _ = stdin.write_all(format!("{key}\n").as_bytes());
    }
    let end = Instant::now() + Duration::from_secs(20);
    while process.is_running() && Instant::now() < end {
        sleep(Duration::from_millis(20));
    }
    Ok(process.stop())
}

impl Process {
    #[cfg(not(windows))]
    fn guard(child: Child) -> io::Result<Process> {
        Ok(Process { child })
    }

    #[cfg(windows)]
    fn guard(mut child: Child) -> io::Result<Process> {
        match job::Job::around(&child) {
            Ok(job) => Ok(Process { child, _job: job }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }
}

#[cfg(windows)]
mod job {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;
    use std::ptr;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// Windows ends the process when this handle closes, even if Nightjar crashes.
    pub struct Job {
        _handle: OwnedHandle,
    }

    impl Job {
        pub fn around(child: &Child) -> io::Result<Job> {
            // SAFETY: the job handle is checked and owned before use, `limits` outlives the call
            // that reads it, and the child's handle stays open while `child` is borrowed.
            unsafe {
                let raw = CreateJobObjectW(ptr::null(), ptr::null());
                if raw.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let handle = OwnedHandle::from_raw_handle(raw);
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    handle.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                );
                if set == 0
                    || AssignProcessToJobObject(handle.as_raw_handle(), child.as_raw_handle()) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(Job { _handle: handle })
            }
        }
    }
}
