use tokio::process::{Child, Command};

/// Owns the operating-system process group or job for one invocation.
pub(crate) struct ChildProcess {
    #[cfg(unix)]
    group: Option<u32>,
    #[cfg(windows)]
    job: std::os::windows::io::OwnedHandle,
}

impl ChildProcess {
    pub(crate) fn spawn(command: &mut Command) -> std::io::Result<(Child, Self)> {
        command.kill_on_drop(true);
        #[cfg(unix)]
        {
            command.process_group(0);
            let child = command.spawn()?;
            let group = child.id();
            Ok((child, Self { group }))
        }
        #[cfg(windows)]
        {
            win::spawn(command)
        }
        #[cfg(not(any(unix, windows)))]
        {
            Ok((command.spawn()?, Self {}))
        }
    }

    pub(crate) fn disarm(&mut self) {
        #[cfg(unix)]
        {
            self.group = None;
        }
    }
}

impl Drop for ChildProcess {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.group {
            // A negative PID addresses all members of the group we created.
            unsafe { libc::kill(-(pid as libc::pid_t), libc::SIGKILL) };
        }
        #[cfg(windows)]
        let _ = &self.job;
    }
}

#[cfg(windows)]
mod win {
    use super::{Child, ChildProcess, Command};
    use std::io::{Error, Result};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::*;

    pub(super) fn spawn(command: &mut Command) -> Result<(Child, ChildProcess)> {
        // Set kill-on-close before spawning so assignment failures abort the invocation.
        let raw_job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw_job.is_null() { return Err(Error::last_os_error()); }
        let job = unsafe { OwnedHandle::from_raw_handle(raw_job) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe { SetInformationJobObject(job.as_raw_handle(), JobObjectExtendedLimitInformation, (&limits as *const _).cast(), std::mem::size_of_val(&limits) as u32) } == 0 {
            return Err(Error::last_os_error());
        }
        // Start suspended so no child code runs before the job owns its process tree.
        command.creation_flags(CREATE_SUSPENDED);
        let child = command.spawn()?;
        let handle = child.raw_handle().ok_or_else(|| Error::other("process has no handle"))?;
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), handle) } == 0 {
            return Err(Error::last_os_error());
        }
        let pid = child.id().ok_or_else(|| Error::other("process has no ID"))?;
        resume_child(pid)?;
        Ok((child, ChildProcess { job }))
    }

    fn resume_child(pid: u32) -> Result<()> {
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snap == INVALID_HANDLE_VALUE { return Err(Error::last_os_error()); }
        let snap = unsafe { OwnedHandle::from_raw_handle(snap) };
        let mut entry = THREADENTRY32 { dwSize: std::mem::size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut ok = unsafe { Thread32First(snap.as_raw_handle(), &mut entry) } != 0;
        while ok {
            if entry.th32OwnerProcessID == pid {
                let raw = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if raw.is_null() { return Err(Error::last_os_error()); }
                let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(Error::last_os_error());
                }
                return Ok(());
            }
            ok = unsafe { Thread32Next(snap.as_raw_handle(), &mut entry) } != 0;
        }
        Err(Error::other("could not find the suspended child thread"))
    }
}
