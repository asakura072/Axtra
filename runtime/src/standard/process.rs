use super::*;
use std::ffi::OsString;
use std::process::{Child, Command, ExitStatus};

static CHILDREN: Registry<Mutex<Child>> = Registry::new();
static ENVIRONMENT: LazyLock<Mutex<HashMap<String, Option<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn environment_name(key: &str) -> FaultResult<String> {
    if key.is_empty() || key.contains(['=', '\0']) {
        return Err(value_error("invalid environment variable name"));
    }
    Ok(if cfg!(windows) {
        key.to_uppercase()
    } else {
        key.to_owned()
    })
}

fn environment_get(key: &str) -> FaultResult<Option<OsString>> {
    let name = environment_name(key)?;
    Ok(match mutex(&ENVIRONMENT).get(&name) {
        Some(value) => value.as_deref().map(OsString::from),
        None => std::env::var_os(key),
    })
}

fn child_command(program: &str) -> Command {
    let mut command = Command::new(program);
    for (key, value) in &*mutex(&ENVIRONMENT) {
        if let Some(value) = value {
            command.env(key, value);
        } else {
            command.env_remove(key);
        }
    }
    command
}

fn exit_status(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status
            .code()
            .unwrap_or_else(|| -status.signal().unwrap_or(1))
    }
    #[cfg(not(unix))]
    status.code().unwrap_or(-1)
}

fn terminate(child: &mut Child, force: bool) -> std::io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    #[cfg(unix)]
    if !force {
        // The child has not been reaped, so its PID cannot have been reused.
        return if unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) } == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        };
    }
    let _ = force;
    child.kill()
}

impl State {
    #[inline(always)]
    pub(super) fn std_process<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
    ) -> FaultResult<Handle> {
        match OP {
            PSPAWN => {
                let program = self.word(a)?;
                let mut command = child_command(&program);
                if b != 0 {
                    let (args, bound, zero) = self.array(b)?;
                    for index in 0..bound.unwrap_or(args.len()) {
                        command.arg(
                            self.word(args.get(index).copied().unwrap_or(zero))?
                                .as_ref(),
                        );
                    }
                }
                output::flush_pending().map_err(os_error("IoError"))?;
                let child = command.spawn().map_err(os_error("ProcessError"))?;
                Ok(self.std_box_uint(CHILDREN.insert(Mutex::new(child))))
            }
            PCURRENT_ID => Ok(self.std_box_uint(u64::from(std::process::id()))),
            PROC_EXIT => {
                let code = self.fixed(a)?.bits as i32;
                if let Err(error) = output::flush_pending() {
                    eprintln!("IoError: {error}");
                }
                std::process::exit(code)
            }
            PROC_WAIT | TRY_WAIT | EXIT_CODE | TERMINATE | KILL | PCLOSE => {
                let id = self.std_uint(a)?;
                let child = CHILDREN.get(id)?;
                if matches!(OP, KILL | TERMINATE) {
                    terminate(&mut mutex(&child), OP == KILL).map_err(os_error("ProcessError"))?;
                    return Ok(0);
                }
                if OP == PCLOSE {
                    if mutex(&child)
                        .try_wait()
                        .map_err(os_error("ProcessError"))?
                        .is_none()
                    {
                        return Err(Fault::new(
                            "ProcessError",
                            "wait for the child or terminate it before closing",
                        ));
                    }
                    CHILDREN.remove(id)?;
                    return Ok(0);
                }
                loop {
                    let status = mutex(&child).try_wait().map_err(os_error("ProcessError"))?;
                    if let Some(status) = status {
                        return Ok(self.std_box_int(exit_status(status)));
                    }
                    if OP != PROC_WAIT {
                        return Ok(0);
                    }
                    // Let another Axtra thread terminate the process while this one waits.
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            _ => unreachable!(),
        }
    }

    #[inline(always)]
    pub(super) fn std_environment<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
    ) -> FaultResult<Handle> {
        let path = match OP {
            GET_ENV => {
                let key = self.word(a)?;
                return match environment_get(&key)? {
                    Some(value) => {
                        let value = value
                            .into_string()
                            .map_err(|_| value_error("environment variable is not UTF-8"))?;
                        Ok(self.std_box_text(value))
                    }
                    None => Ok(0),
                };
            }
            SET_ENV | REMOVE_ENV => {
                let name = environment_name(&self.word(a)?)?;
                let value = if OP == SET_ENV {
                    let value = self.word(b)?;
                    if value.contains('\0') {
                        return Err(value_error("environment variable contains NUL"));
                    }
                    Some(value.into_owned())
                } else {
                    None
                };
                mutex(&ENVIRONMENT).insert(name, value);
                return Ok(0);
            }
            SET_CURRENT_DIR => {
                std::env::set_current_dir(self.word(a)?.as_ref()).map_err(os_error("IoError"))?;
                return Ok(0);
            }
            CURRENT_DIR => std::env::current_dir().map_err(os_error("IoError"))?,
            TEMP_DIR => std::env::temp_dir(),
            HOME_DIR => {
                let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
                match environment_get(key)?
                    .map(std::path::PathBuf::from)
                    .or_else(std::env::home_dir)
                {
                    Some(path) => path,
                    None => return Ok(0),
                }
            }
            _ => unreachable!(),
        };
        let path = path
            .into_os_string()
            .into_string()
            .map_err(|_| value_error("path is not UTF-8"))?;
        Ok(self.std_box_text(path))
    }
}
