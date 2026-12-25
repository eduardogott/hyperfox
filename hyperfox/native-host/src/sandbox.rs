/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Restricts what plugin processes can reach. `hyperfox/docs/security.md`
//! describes the policy and what it doesn't cover.
//!
//! The host launches itself again with [`LAUNCH_FLAG`]. That process applies the
//! restrictions to itself and then turns into the plugin.

use std::path::Path;
use std::process::Command;

use hyperfox_plugin_sdk::protocol::Sandbox;

use crate::frames::FrameMemory;

pub const LAUNCH_FLAG: &str = "--launch";

pub struct Policy<'a> {
    pub sandbox: Sandbox,
    /// Set for plugins shown in a tab, which never get to the display.
    pub frames: Option<&'a FrameMemory>,
    pub executable: &'a Path,
    pub directory: &'a Path,
    pub data_dir: &'a Path,
    pub network: bool,
}

#[cfg(not(target_os = "linux"))]
pub fn detect(_: hyperfox_plugin_sdk::protocol::Display) -> Sandbox {
    Sandbox::None
}

/// Returns the command that starts the plugin, without environment or stdio.
pub fn command(policy: &Policy) -> std::io::Result<Command> {
    #[cfg(target_os = "linux")]
    return linux::command(policy);
    #[cfg(not(target_os = "linux"))]
    Ok(Command::new(policy.executable))
}

#[cfg(target_os = "linux")]
pub use linux::{detect, launch};

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::env;
    use std::error::Error;
    use std::ffi::OsString;
    use std::fs;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use hyperfox_plugin_sdk::protocol::{Display, Sandbox, FRAMES_FD};
    use landlock::{
        path_beneath_rules, Access, AccessFs, BitFlags, Ruleset, RulesetAttr, RulesetCreatedAttr,
        RulesetStatus, Scope, ABI,
    };
    use seccompiler::{
        apply_filter, sock_filter, BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp,
        SeccompCondition, SeccompFilter, SeccompRule,
    };

    use super::{Policy, LAUNCH_FLAG};

    /// Newer kernels enforce more of this; older ones what they know.
    const LANDLOCK_ABI: ABI = ABI::V9;

    const PROGRAM_DIRS: &[&str] = &[
        "/bin",
        "/gnu/store",
        "/lib",
        "/lib32",
        "/lib64",
        "/nix/store",
        "/run/current-system",
        "/run/opengl-driver",
        "/sbin",
        "/usr",
    ];
    const READABLE: &[&str] = &[
        "/etc/X11",
        "/etc/alternatives",
        "/etc/ca-certificates",
        "/etc/crypto-policies",
        "/etc/drirc",
        "/etc/egl",
        "/etc/fonts",
        "/etc/glvnd",
        "/etc/ld.so.cache",
        "/etc/localtime",
        "/etc/pki",
        "/etc/ssl",
        "/etc/vulkan",
        "/proc/cpuinfo",
        "/proc/driver/nvidia",
        "/proc/meminfo",
        "/proc/self",
        "/proc/sys/vm/overcommit_memory",
        "/sys/bus/pci",
        "/sys/class/drm",
        "/sys/dev/char",
        "/sys/devices",
        "/var/cache/fontconfig",
        "/var/lib/ca-certificates",
    ];
    const READABLE_WITH_NETWORK: &[&str] = &[
        "/etc/gai.conf",
        "/etc/host.conf",
        "/etc/hosts",
        "/etc/nsswitch.conf",
        "/etc/resolv.conf",
        "/run/NetworkManager/resolv.conf",
        "/run/resolvconf",
        "/run/systemd/resolve",
    ];
    const DEVICES: &[&str] = &[
        "/dev/full",
        "/dev/null",
        "/dev/nvidia-modeset",
        "/dev/nvidia-uvm",
        "/dev/nvidia0",
        "/dev/nvidiactl",
        "/dev/random",
        "/dev/urandom",
        "/dev/zero",
    ];
    const FORWARDED_ENV: &[&str] = &[
        "LANG",
        "PATH",
        "TZ",
        "XDG_CURRENT_DESKTOP",
        "XDG_DATA_DIRS",
        "XDG_SESSION_TYPE",
    ];

    type Result<T> = std::result::Result<T, Box<dyn Error>>;

    /// Returns how well this system can isolate a plugin.
    pub fn detect(display: Display) -> Sandbox {
        const LANDLOCK_CREATE_RULESET_VERSION: libc::c_uint = 1;
        // SAFETY: with this flag the kernel only returns a number.
        let abi = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<libc::c_void>(),
                0usize,
                LANDLOCK_CREATE_RULESET_VERSION,
            )
        };
        if abi < 1 {
            Sandbox::None
        } else if display == Display::Window && is_set("DISPLAY") && !is_set("WAYLAND_DISPLAY") {
            // X11 lets every client read the keyboard and drive other windows.
            Sandbox::Partial
        } else {
            Sandbox::Full
        }
    }

    fn is_set(name: &str) -> bool {
        env::var_os(name).is_some_and(|v| !v.is_empty())
    }

    pub fn command(policy: &Policy) -> io::Result<Command> {
        let mut command = Command::new(env::current_exe()?);
        command
            .arg(LAUNCH_FLAG)
            .arg(match policy.sandbox {
                Sandbox::None => "none",
                Sandbox::Partial => "partial",
                Sandbox::Full => "full",
            })
            .arg(if policy.network { "network" } else { "offline" })
            .arg(match policy.frames {
                Some(frames) => frames.fd().to_string(),
                None => "window".into(),
            })
            .args([policy.directory, policy.data_dir, policy.executable]);
        Ok(command)
    }

    /// Becomes the plugin. Only returns if that fails.
    pub fn launch(args: Vec<OsString>) -> Result<()> {
        let [sandbox, network, display, directory, data_dir, executable] = args.as_slice() else {
            return Err("wrong arguments".into());
        };
        close_inherited_descriptors()?;
        if display != "window" {
            pass_frames(display.to_str().ok_or("wrong descriptor")?.parse()?)?;
        }
        if sandbox == "none" {
            return Err(Command::new(executable).exec().into());
        }
        let x11 = sandbox == "partial";
        let network = network == "network";
        let data_dir = Path::new(data_dir);

        let mut command = Command::new(executable);
        command
            .env_clear()
            .envs(env::vars_os().filter(|(name, _)| {
                name.to_str()
                    .is_some_and(|n| FORWARDED_ENV.contains(&n) || n.starts_with("LC_"))
            }))
            .env("HOME", data_dir)
            .env("TMPDIR", data_dir);

        let mut readable = READABLE.iter().map(PathBuf::from).collect::<Vec<_>>();
        let mut sockets = Vec::new();
        if network {
            readable.extend(READABLE_WITH_NETWORK.iter().map(PathBuf::from));
        }
        if x11 {
            command.env("DISPLAY", env::var_os("DISPLAY").unwrap_or_default());
            sockets.push("/tmp/.X11-unix");
            if let Some(cookie) = x11_cookie() {
                command.env("XAUTHORITY", &cookie);
                readable.push(cookie);
            }
        } else if display == "window" && is_set("WAYLAND_DISPLAY") {
            // Handing over the connection means that the plugin never needs to
            // create Unix sockets, which also lead to D-Bus and systemd.
            let socket = connect_to_wayland()?;
            // SAFETY: the descriptor is open; this lets the plugin inherit it.
            if unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_SETFD, 0) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
            command.env("WAYLAND_SOCKET", socket.as_raw_fd().to_string());
            std::mem::forget(socket);
        }

        restrict_files(Path::new(directory), data_dir, &readable, &sockets)?;
        for filter in syscall_filters(network, x11)? {
            apply_filter(&filter)?;
        }
        Err(command.exec().into())
    }

    fn close_inherited_descriptors() -> io::Result<()> {
        const FIRST: libc::c_uint = libc::STDERR_FILENO as libc::c_uint + 1;
        // SAFETY: only marks descriptors to be closed when the plugin starts.
        let result = unsafe {
            libc::syscall(
                libc::SYS_close_range,
                FIRST,
                libc::c_uint::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn pass_frames(fd: libc::c_int) -> io::Result<()> {
        // SAFETY: nothing uses the target yet: `launch` only opens files later.
        let result = unsafe {
            if fd == FRAMES_FD {
                libc::fcntl(fd, libc::F_SETFD, 0)
            } else {
                libc::dup2(fd, FRAMES_FD)
            }
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn x11_cookie() -> Option<PathBuf> {
        env::var_os("XAUTHORITY")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".Xauthority")))
    }

    fn connect_to_wayland() -> Result<UnixStream> {
        // Joining an absolute path replaces the directory.
        let path = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default())
            .join(env::var_os("WAYLAND_DISPLAY").unwrap_or_default());
        UnixStream::connect(&path)
            .map_err(|e| format!("cannot connect to {}: {e}", path.display()).into())
    }

    fn restrict_files(
        directory: &Path,
        data_dir: &Path,
        readable: &[PathBuf],
        sockets: &[&str],
    ) -> Result<()> {
        let all = AccessFs::from_all(LANDLOCK_ABI);
        let read: BitFlags<AccessFs> = AccessFs::ReadFile | AccessFs::ReadDir;
        let program = read | AccessFs::Execute;
        let device = AccessFs::ReadFile | AccessFs::WriteFile | AccessFs::IoctlDev;
        let mut devices = DEVICES.iter().map(PathBuf::from).collect::<Vec<_>>();
        // Not the card devices, which control the screen.
        for entry in fs::read_dir("/dev/dri").into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with("renderD") {
                devices.push(entry.path());
            }
        }

        let mut scope = Scope::from_all(LANDLOCK_ABI);
        if !sockets.is_empty() {
            // libxcb tries the display's abstract socket first, and only falls
            // back to the other one if the first doesn't exist.
            scope.remove(Scope::AbstractUnixSocket);
        }

        // Missing paths are skipped, which grants less.
        let status = Ruleset::default()
            .handle_access(all)?
            .scope(scope)?
            .create()?
            .add_rules(path_beneath_rules(PROGRAM_DIRS, program))?
            .add_rules(path_beneath_rules([directory], program))?
            .add_rules(path_beneath_rules(readable, read))?
            .add_rules(path_beneath_rules(["/dev/dri"], AccessFs::ReadDir))?
            .add_rules(path_beneath_rules(devices, device))?
            .add_rules(path_beneath_rules(sockets, AccessFs::ResolveUnix))?
            .add_rules(path_beneath_rules(
                [data_dir],
                all & !(program & !read) & !BitFlags::from(AccessFs::ResolveUnix),
            ))?
            .restrict_self()?;
        if status.ruleset == RulesetStatus::NotEnforced {
            return Err("the kernel doesn't support Landlock".into());
        }
        Ok(())
    }

    /// Landlock doesn't cover these.
    fn syscall_filters(network: bool, x11: bool) -> Result<Vec<BpfProgram>> {
        let mut denied: BTreeMap<i64, Vec<SeccompRule>> = [
            // Reaching into other processes and the kernel.
            libc::SYS_bpf,
            libc::SYS_io_uring_enter,
            libc::SYS_io_uring_register,
            libc::SYS_io_uring_setup,
            libc::SYS_kcmp,
            libc::SYS_perf_event_open,
            libc::SYS_pidfd_getfd,
            libc::SYS_process_madvise,
            libc::SYS_process_vm_readv,
            libc::SYS_process_vm_writev,
            libc::SYS_ptrace,
            libc::SYS_setns,
            libc::SYS_unshare,
            libc::SYS_userfaultfd,
            // State shared by all of the user's processes.
            libc::SYS_add_key,
            libc::SYS_keyctl,
            libc::SYS_mq_open,
            libc::SYS_mq_unlink,
            libc::SYS_request_key,
            // Changing or watching files by path.
            libc::SYS_fanotify_mark,
            libc::SYS_fchmodat,
            libc::SYS_fchmodat2,
            libc::SYS_fchownat,
            libc::SYS_inotify_add_watch,
            libc::SYS_lremovexattr,
            libc::SYS_lsetxattr,
            libc::SYS_removexattr,
            libc::SYS_setxattr,
            libc::SYS_truncate,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_chmod,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_chown,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_futimesat,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_lchown,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_utime,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_utimes,
        ]
        .into_iter()
        .map(|number| (number, Vec::new()))
        .collect();

        // Without a path, it changes an open file.
        denied.insert(
            libc::SYS_utimensat,
            vec![rule([qword(1, SeccompCmpOp::Ne, 0)?])?],
        );
        denied.insert(
            libc::SYS_ioctl,
            vec![
                rule([dword(1, SeccompCmpOp::Eq, libc::TIOCSTI)?])?,
                rule([dword(1, SeccompCmpOp::Eq, libc::TIOCLINUX)?])?,
            ],
        );
        let namespaces = [
            libc::CLONE_NEWCGROUP,
            libc::CLONE_NEWIPC,
            libc::CLONE_NEWNET,
            libc::CLONE_NEWNS,
            libc::CLONE_NEWPID,
            libc::CLONE_NEWUSER,
            libc::CLONE_NEWUTS,
        ];
        denied.insert(
            libc::SYS_clone,
            namespaces
                .into_iter()
                .map(|flag| {
                    let flag = flag as u64;
                    rule([qword(0, SeccompCmpOp::MaskedEq(flag), flag)?])
                })
                .collect::<Result<_>>()?,
        );

        let mut families = Vec::new();
        if network {
            // Resolving names needs netlink.
            families.extend([libc::AF_INET, libc::AF_INET6, libc::AF_NETLINK]);
        }
        if x11 {
            families.push(libc::AF_UNIX);
        } else {
            for number in [
                libc::SYS_msgget,
                libc::SYS_semget,
                libc::SYS_shmat,
                libc::SYS_shmget,
            ] {
                denied.insert(number, Vec::new());
            }
        }
        let other_family = families
            .into_iter()
            .map(|family| dword(0, SeccompCmpOp::Ne, family as u64))
            .collect::<Result<Vec<_>>>()?;
        denied.insert(
            libc::SYS_socket,
            if other_family.is_empty() {
                Vec::new()
            } else {
                vec![rule(other_family)?]
            },
        );
        // Unlike stream pairs, datagram pairs can still send to other sockets.
        denied.insert(
            libc::SYS_socketpair,
            vec![
                rule([dword(
                    1,
                    SeccompCmpOp::MaskedEq(0xf),
                    libc::SOCK_DGRAM as u64,
                )?])?,
                // An alias of SOCK_DGRAM for Unix sockets.
                rule([dword(
                    1,
                    SeccompCmpOp::MaskedEq(0xf),
                    libc::SOCK_RAW as u64,
                )?])?,
            ],
        );

        // Its flags are in memory, out of reach for a filter. C libraries fall
        // back to `clone` when it is missing.
        let missing = BTreeMap::from([(libc::SYS_clone3, Vec::new())]);
        Ok(vec![
            filter(denied, libc::EPERM)?,
            filter(missing, libc::ENOSYS)?,
        ])
    }

    fn rule(conditions: impl Into<Vec<SeccompCondition>>) -> Result<SeccompRule> {
        Ok(SeccompRule::new(conditions.into())?)
    }

    fn dword(arg: u8, op: SeccompCmpOp, value: u64) -> Result<SeccompCondition> {
        Ok(SeccompCondition::new(
            arg,
            SeccompCmpArgLen::Dword,
            op,
            value,
        )?)
    }

    fn qword(arg: u8, op: SeccompCmpOp, value: u64) -> Result<SeccompCondition> {
        Ok(SeccompCondition::new(
            arg,
            SeccompCmpArgLen::Qword,
            op,
            value,
        )?)
    }

    fn filter(rules: BTreeMap<i64, Vec<SeccompRule>>, errno: i32) -> Result<BpfProgram> {
        let program: BpfProgram = SeccompFilter::new(
            rules,
            SeccompAction::Allow,
            SeccompAction::Errno(errno as u32),
            env::consts::ARCH.try_into()?,
        )?
        .try_into()?;
        #[cfg(target_arch = "x86_64")]
        let program = [&reject_x32()[..], &program].concat();
        Ok(program)
    }

    /// The x32 ABI has its own numbers for the same system calls, and
    /// `seccompiler` doesn't tell it apart.
    #[cfg(target_arch = "x86_64")]
    fn reject_x32() -> [sock_filter; 3] {
        const X32_SYSCALL_BIT: u32 = 0x4000_0000;
        let instruction = |code: u32, jt, jf, k| sock_filter {
            code: code as u16,
            jt,
            jf,
            k,
        };
        [
            instruction(
                libc::BPF_LD | libc::BPF_W | libc::BPF_ABS,
                0,
                0,
                std::mem::offset_of!(libc::seccomp_data, nr) as u32,
            ),
            instruction(
                libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K,
                0,
                1,
                X32_SYSCALL_BIT,
            ),
            instruction(
                libc::BPF_RET | libc::BPF_K,
                0,
                0,
                libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32,
            ),
        ]
    }
}
