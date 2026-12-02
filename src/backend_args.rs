use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Default)]
pub struct BackendArgs {
    driver: Vec<OsString>,
    optimizer: Vec<OsString>,
    codegen: Vec<OsString>,
}

impl BackendArgs {
    pub fn parse(
        &mut self,
        arg: &str,
        remaining: &mut impl Iterator<Item = OsString>,
    ) -> Result<bool, String> {
        let (name, attached) = arg
            .split_once('=')
            .map_or((arg, None), |(name, value)| (name, Some(value)));
        let (target, prefix) = match name {
            "-D" | "--driver-arg" => (&mut self.driver, None),
            "-M" | "--llvm-arg" => (&mut self.driver, Some("-mllvm")),
            "-X" | "--linker-arg" => (&mut self.driver, Some("-Xlinker")),
            "-P" | "--opt-arg" => (&mut self.optimizer, None),
            "-G" | "--llc-arg" => (&mut self.codegen, None),
            _ => return Ok(false),
        };
        let value = attached
            .map(OsString::from)
            .or_else(|| remaining.next())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("expected one argument after {name}"))?;
        if let Some(prefix) = prefix {
            target.push(prefix.into());
        }
        target.push(value);
        Ok(true)
    }

    pub fn forward_to(&self, command: &mut Command) {
        for (flag, values) in [
            ("--driver-arg", &self.driver),
            ("--opt-arg", &self.optimizer),
            ("--llc-arg", &self.codegen),
        ] {
            for value in values {
                command.arg(flag).arg(value);
            }
        }
    }

    pub fn driver_args(&self) -> &[OsString] {
        &self.driver
    }

    pub fn prepare_input(
        &self,
        mut input: PathBuf,
        directory: &Path,
        triple: &str,
        opt_level: &str,
        windows: bool,
    ) -> Result<PathBuf, String> {
        if !self.optimizer.is_empty() {
            let output = directory.join("optimized.ll");
            let mut defaults = Vec::new();
            if !has_option(&self.optimizer, "mtriple") {
                defaults.push(format!("-mtriple={triple}"));
            }
            if !has_option(&self.optimizer, "S") {
                defaults.push("-S".into());
            }
            run_stage(
                "opt",
                "AXC_OPT",
                &self.optimizer,
                &defaults,
                &input,
                &output,
            )?;
            input = output;
        }
        if !self.codegen.is_empty() {
            let output = directory.join(if windows { "program.obj" } else { "program.o" });
            let mut defaults = Vec::new();
            if !has_option(&self.codegen, "mtriple") {
                defaults.push(format!("-mtriple={triple}"));
            }
            if !["O", "O0", "O1", "O2", "O3"]
                .iter()
                .any(|name| has_option(&self.codegen, name))
            {
                let level = if matches!(opt_level, "s" | "z") {
                    "2"
                } else {
                    opt_level
                };
                defaults.push(format!("-O{level}"));
            }
            if !has_option(&self.codegen, "filetype") {
                defaults.push("-filetype=obj".into());
            }
            if !windows && !has_option(&self.codegen, "relocation-model") {
                defaults.push("-relocation-model=pic".into());
            }
            run_stage("llc", "AXC_LLC", &self.codegen, &defaults, &input, &output)?;
            input = output;
        }
        Ok(input)
    }
}

fn has_option(args: &[OsString], name: &str) -> bool {
    args.iter().any(|arg| {
        arg.to_str()
            .filter(|arg| arg.starts_with('-'))
            .map(|arg| arg.trim_start_matches('-'))
            .is_some_and(|arg| {
                arg == name
                    || arg
                        .strip_prefix(name)
                        .is_some_and(|rest| rest.starts_with('='))
            })
    })
}

fn run_stage(
    tool: &str,
    override_var: &str,
    args: &[OsString],
    defaults: &[String],
    input: &Path,
    output: &Path,
) -> Result<(), String> {
    let executable = std::env::var_os(override_var).unwrap_or_else(|| tool.into());
    let status = Command::new(executable)
        .args(defaults)
        .args(args)
        .arg(input)
        .arg("-o")
        .arg(output)
        .status()
        .map_err(|err| format!("could not run {tool}: {err}. Set {override_var} to its path"))?;
    if !status.success() {
        return Err(format!("{tool} failed with {status}"));
    }
    if !output.is_file() {
        return Err(format!("{tool} did not produce {}", output.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::BackendArgs;
    use std::ffi::OsString;

    #[test]
    fn routes_backend_arguments_in_order_without_splitting_values() {
        let mut args = BackendArgs::default();
        let mut following = [OsString::from("-verify-machineinstrs")].into_iter();
        assert!(args.parse("--driver-arg=-Oz", &mut following).unwrap());
        assert!(args.parse("--llvm-arg", &mut following).unwrap());
        assert!(
            args.parse("--linker-arg=/MAP:dir with spaces/file.map", &mut following)
                .unwrap()
        );
        assert!(
            args.parse("--opt-arg=-passes=verify,instcombine", &mut following)
                .unwrap()
        );
        assert!(args.parse("--llc-arg=-O3", &mut following).unwrap());

        let mut short = BackendArgs::default();
        let mut value = [OsString::from("-verify-machineinstrs")].into_iter();
        for flag in ["-D=-Oz", "-M", "-X=/MAP:dir with spaces/file.map", "-P=-passes=verify,instcombine", "-G=-O3"] {
            assert!(short.parse(flag, &mut value).unwrap());
        }
        assert_eq!(short.driver, args.driver);
        assert_eq!(short.optimizer, args.optimizer);
        assert_eq!(short.codegen, args.codegen);

        assert_eq!(
            args.driver,
            [
                "-Oz",
                "-mllvm",
                "-verify-machineinstrs",
                "-Xlinker",
                "/MAP:dir with spaces/file.map"
            ]
        );
        assert_eq!(args.optimizer, ["-passes=verify,instcombine"]);
        assert_eq!(args.codegen, ["-O3"]);
    }

    #[test]
    fn missing_backend_argument_is_reported() {
        let mut args = BackendArgs::default();
        let empty = &mut std::iter::empty();
        assert!(args.parse("--llc-arg", empty).is_err());
        assert!(args.parse("--opt-arg=", empty).is_err());
        assert!(!args.parse("--unknown-arg=foo", empty).unwrap());
    }
}
