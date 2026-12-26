/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr;

use hyperfox_plugin_sdk::protocol::Sandbox;
use windows_sys::core::{s, w, HRESULT, PWSTR};
use windows_sys::Win32::Foundation::{
    LocalFree, SetHandleInformation, ERROR_ALREADY_EXISTS, HANDLE, HANDLE_FLAG_INHERIT,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W,
    GRANT_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    CreateWellKnownSid, EqualSid, FreeSid, GetAce, WinCapabilityInternetClientSid,
    WinCapabilityPrivateNetworkClientServerSid, ACCESS_ALLOWED_ACE, ACL, CONTAINER_INHERIT_ACE,
    DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_CAPABILITIES, SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, WELL_KNOWN_SID_TYPE,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECTINFOCLASS,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, SE_GROUP_ENABLED};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

use super::Policy;
use crate::frames::FrameMemory;

/// Longer names aren't valid for app containers.
const MAX_CONTAINER_NAME: usize = 64;

const READ: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
const READ_WRITE: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE | FILE_DELETE_CHILD;

/// Returns how well this system can isolate plugins.
pub fn detect() -> Sandbox {
    if is_wine() || Container::new("test").is_err() {
        return Sandbox::None;
    }
    Sandbox::Full
}

/// Wine aborts programs that ask for a container.
fn is_wine() -> bool {
    // SAFETY: the names are terminated, and every process has this library.
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll"));
        GetProcAddress(ntdll, s!("wine_get_version")).is_some()
    }
}

/// Where the plugin finds the shared memory. Inherited handles keep their value.
pub fn frames_for_plugin(frames: &FrameMemory) -> u64 {
    frames.handle() as u64
}

/// Dropping it ends the process and everything that it started.
pub struct Process {
    process: OwnedHandle,
    _job: OwnedHandle,
}

impl Process {
    /// Returns `None` while the process runs, and then whether it succeeded.
    pub fn try_wait(&mut self) -> io::Result<Option<bool>> {
        // SAFETY: the handle is open.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            WAIT_TIMEOUT => return Ok(None),
            WAIT_OBJECT_0 => {}
            _ => return Err(io::Error::last_os_error()),
        }
        let mut code = 0;
        // SAFETY: as above.
        check(unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) })?;
        Ok(Some(code == 0))
    }

    pub fn kill(&mut self) {
        // SAFETY: the handle is open.
        unsafe {
            TerminateProcess(self.process.as_raw_handle(), 1);
            WaitForSingleObject(self.process.as_raw_handle(), INFINITE);
        }
    }
}

pub fn spawn(policy: &Policy) -> io::Result<(Process, File, File)> {
    let (child_stdin, stdin) = io::pipe()?;
    let (stdout, child_stdout) = io::pipe()?;
    let handles = [
        child_stdin.as_raw_handle(),
        child_stdout.as_raw_handle(),
        policy.frames.handle(),
        // SAFETY: only returns a handle that this process has anyway.
        unsafe { GetStdHandle(STD_ERROR_HANDLE) },
    ];
    let mut inherited: Vec<HANDLE> = Vec::new();
    for handle in handles {
        // SAFETY: it fails if the handle isn't valid, like a missing stderr.
        let inherits =
            unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
        if inherits != 0 {
            inherited.push(handle);
        }
    }

    let mut environment: Vec<(OsString, OsString)> = super::environment().collect();
    let mut attributes = Attributes::new(2)?;
    // SAFETY: the list lives until after `CreateProcessW`.
    unsafe {
        attributes.set(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            inherited.as_ptr().cast(),
            size_of_val(inherited.as_slice()),
        )?;
    }

    let container;
    let mut capability_sids = Vec::new();
    let mut capabilities = Vec::new();
    let security;
    if policy.sandbox == Sandbox::Full {
        container = Container::new(policy.plugin_id)?;
        if policy.network {
            capability_sids.push(well_known_sid(WinCapabilityInternetClientSid)?);
            capability_sids.push(well_known_sid(WinCapabilityPrivateNetworkClientServerSid)?);
        }
        for sid in &mut capability_sids {
            capabilities.push(SID_AND_ATTRIBUTES {
                Sid: sid.as_mut_ptr().cast(),
                Attributes: SE_GROUP_ENABLED as u32,
            });
        }
        // This isn't allowed below Program Files, which isolated programs can
        // read anyway. If they can't, starting the plugin fails.
        let _ = container.allow(policy.directory, READ);
        container.allow(policy.data_dir, READ_WRITE)?;
        security = SECURITY_CAPABILITIES {
            AppContainerSid: container.0,
            Capabilities: capabilities.as_mut_ptr(),
            CapabilityCount: capabilities.len() as u32,
            Reserved: 0,
        };
        // SAFETY: as above, for everything that this points to.
        unsafe {
            attributes.set(
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                ptr::from_ref(&security).cast(),
                size_of_val(&security),
            )?;
        }
        environment.retain(|(name, _)| {
            ["PATH", "SYSTEMDRIVE", "SYSTEMROOT"]
                .iter()
                .any(|kept| name.eq_ignore_ascii_case(kept))
        });
        for name in ["LOCALAPPDATA", "TEMP", "TMP", "USERPROFILE"] {
            environment.push((name.into(), policy.data_dir.into()));
        }
    }

    let job = create_job()?;
    let executable = simplified(policy.executable);
    let mut command_line = wide(OsStr::new(&format!("\"{}\"", executable.display())));
    // SAFETY: zeroes are valid for these structures.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = handles[0];
    startup.StartupInfo.hStdOutput = handles[1];
    startup.StartupInfo.hStdError = handles[3];
    startup.lpAttributeList = attributes.list();
    // SAFETY: all strings are terminated, and everything outlives the call. The
    // new handles have one owner.
    let process = unsafe {
        check(CreateProcessW(
            wide(executable.as_os_str()).as_ptr(),
            command_line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            1,
            CREATE_NO_WINDOW
                | CREATE_SUSPENDED
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            environment_block(environment).as_ptr().cast(),
            wide(simplified(policy.directory).as_os_str()).as_ptr(),
            &startup.StartupInfo,
            &mut started,
        ))?;
        let process = OwnedHandle::from_raw_handle(started.hProcess);
        let thread = OwnedHandle::from_raw_handle(started.hThread);
        if AssignProcessToJobObject(job.as_raw_handle(), started.hProcess) == 0
            || ResumeThread(thread.as_raw_handle()) == u32::MAX
        {
            let error = io::Error::last_os_error();
            TerminateProcess(started.hProcess, 1);
            return Err(error);
        }
        process
    };
    // The next plugin must not get this one's pictures.
    // SAFETY: the handle is open.
    check(unsafe { SetHandleInformation(policy.frames.handle(), HANDLE_FLAG_INHERIT, 0) })?;
    Ok((
        Process { process, _job: job },
        OwnedHandle::from(stdin).into(),
        OwnedHandle::from(stdout).into(),
    ))
}

/// Takes down the plugin together with the host, and keeps it from what other
/// programs share on the desktop.
fn create_job() -> io::Result<OwnedHandle> {
    // SAFETY: the new handle has one owner, and the structures match their
    // classes.
    unsafe {
        let job = CreateJobObjectW(ptr::null(), ptr::null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        set_job_information(&job, JobObjectExtendedLimitInformation, &limits)?;
        let restrictions = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        set_job_information(&job, JobObjectBasicUIRestrictions, &restrictions)?;
        Ok(job)
    }
}

unsafe fn set_job_information<T>(
    job: &OwnedHandle,
    class: JOBOBJECTINFOCLASS,
    information: &T,
) -> io::Result<()> {
    check(SetInformationJobObject(
        job.as_raw_handle(),
        class,
        ptr::from_ref(information).cast(),
        size_of::<T>() as u32,
    ))
}

/// The identity of an isolated plugin, which owns nothing by default.
struct Container(PSID);

impl Container {
    fn new(plugin_id: &str) -> io::Result<Self> {
        let name = container_name(plugin_id)?;
        let name = wide(OsStr::new(&name));
        let mut sid = ptr::null_mut();
        // SAFETY: the strings are terminated, and `drop` frees the result.
        unsafe {
            let result = CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                ptr::null(),
                0,
                &mut sid,
            );
            if result == hresult_from_win32(ERROR_ALREADY_EXISTS) {
                check_hresult(DeriveAppContainerSidFromAppContainerName(
                    name.as_ptr(),
                    &mut sid,
                ))?;
            } else {
                check_hresult(result)?;
            }
        }
        Ok(Self(sid))
    }

    /// Gives access to a directory and everything in it, unless that was done
    /// before. By then a plugin could have put links in it.
    fn allow(&self, path: &Path, access: u32) -> io::Result<()> {
        let mut path = wide(simplified(path).as_os_str());
        let mut current: *mut ACL = ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the path is terminated. `current` points into `descriptor`,
        // which is freed after the last use, like the new list.
        unsafe {
            check_win32(GetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut current,
                ptr::null_mut(),
                &mut descriptor,
            ))?;
            let descriptor = LocalMemory(descriptor);
            if self.is_listed(current) {
                return Ok(());
            }
            let entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: access,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE,
                Trustee: TRUSTEE_W {
                    TrusteeForm: TRUSTEE_IS_SID,
                    ptstrName: self.0 as PWSTR,
                    ..std::mem::zeroed()
                },
            };
            let mut changed: *mut ACL = ptr::null_mut();
            check_win32(SetEntriesInAclW(1, &entry, current, &mut changed))?;
            drop(descriptor);
            let changed = LocalMemory(changed.cast());
            check_win32(SetNamedSecurityInfoW(
                path.as_mut_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                changed.0.cast(),
                ptr::null(),
            ))
        }
    }

    unsafe fn is_listed(&self, list: *const ACL) -> bool {
        if list.is_null() {
            return false;
        }
        (0..u32::from((*list).AceCount)).any(|index| {
            let mut entry = ptr::null_mut();
            if GetAce(list, index, &mut entry) == 0 {
                return false;
            }
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            u32::from((*entry).Header.AceType) == ACCESS_ALLOWED_ACE_TYPE
                && EqualSid(ptr::addr_of_mut!((*entry).SidStart).cast(), self.0) != 0
        })
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: allocated by the system for this.
        unsafe { FreeSid(self.0) };
    }
}

struct LocalMemory(*mut std::ffi::c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        // SAFETY: allocated by the system for this.
        unsafe { LocalFree(self.0) };
    }
}

/// The user can exempt a container from Windows's rules by this name.
fn container_name(plugin_id: &str) -> io::Result<String> {
    let name = format!("hyperfox.{plugin_id}");
    if name.len() > MAX_CONTAINER_NAME {
        return Err(io::Error::other("the plugin's id is too long for Windows"));
    }
    Ok(name)
}

fn well_known_sid(kind: WELL_KNOWN_SID_TYPE) -> io::Result<[u32; SECURITY_MAX_SID_SIZE as usize]> {
    let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize];
    let mut len = size_of_val(&sid) as u32;
    // SAFETY: the buffer is aligned and as large as `len` says.
    check(unsafe { CreateWellKnownSid(kind, ptr::null_mut(), sid.as_mut_ptr().cast(), &mut len) })?;
    Ok(sid)
}

/// Options for a new process.
struct Attributes(Vec<usize>);

impl Attributes {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: the first call only returns the size.
        unsafe {
            InitializeProcThreadAttributeList(ptr::null_mut(), count, 0, &mut size);
            let mut list = Self(vec![0; size.div_ceil(size_of::<usize>())]);
            check(InitializeProcThreadAttributeList(
                list.list(),
                count,
                0,
                &mut size,
            ))?;
            Ok(list)
        }
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }

    /// The value has to outlive the use of the list.
    unsafe fn set(
        &mut self,
        attribute: u32,
        value: *const std::ffi::c_void,
        size: usize,
    ) -> io::Result<()> {
        check(UpdateProcThreadAttribute(
            self.list(),
            0,
            attribute as usize,
            value,
            size,
            ptr::null_mut(),
            ptr::null(),
        ))
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: it was initialized.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

fn environment_block(mut variables: Vec<(OsString, OsString)>) -> Vec<u16> {
    variables.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(wide(&value));
    }
    block.push(0);
    if block.len() == 1 {
        block.push(0);
    }
    block
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// Many programs don't expect the `\\?\` that `canonicalize` adds.
fn simplified(path: &Path) -> PathBuf {
    match path.to_str().and_then(|path| path.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => path.into(),
    }
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn check_win32(error: u32) -> io::Result<()> {
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    Ok(())
}

fn check_hresult(result: HRESULT) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::other(format!("error {result:#x}")));
    }
    Ok(())
}

fn hresult_from_win32(error: u32) -> HRESULT {
    const FACILITY_WIN32: u32 = 7;
    (0x8000_0000 | FACILITY_WIN32 << 16 | error) as HRESULT
}
