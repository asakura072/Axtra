use super::{Compiler, Error, Pos, Result, Ty, TypeName, system::TargetField};
use crate::abi::*;

impl Compiler {
    pub(super) fn c_scalar(&self, name: &str, pos: Pos) -> Result<Option<Ty>> {
        let Some(name) = name.strip_prefix("c_") else {
            return Ok(None);
        };
        let arch = self.target.value(TargetField::Arch);
        let os = self.target.value(TargetField::Os);
        let compiler = self.target.value(TargetField::Compiler);
        let arm64 = arch.starts_with("aarch64") || arch.starts_with("arm64");
        let arm32 = !arm64 && arch.starts_with("arm");
        let apple = matches!(os, "macos" | "ios");
        let windows = os == "windows";
        let small_int = matches!(arch, "avr" | "msp430");
        let code = match name {
            "bool" => BOOL,
            "char" => {
                // Match the backend's default for plain C char on the target.
                let unsigned = ((arm32 || arm64) && !apple && !windows && os != "uefi")
                    || (arch.starts_with("powerpc") && !apple)
                    || arch.starts_with("riscv")
                    || matches!(arch, "csky" | "hexagon" | "s390x" | "xcore" | "xtensa");
                if unsigned { U8 } else { I8 }
            }
            "schar" => I8,
            "uchar" => U8,
            "short" => I16,
            "ushort" => U16,
            "int" if small_int => I16,
            "uint" if small_int => U16,
            "int" => I32,
            "uint" => U32,
            "long" if self.pointer_bits == 64 && !windows => I64,
            "ulong" if self.pointer_bits == 64 && !windows => U64,
            "long" => I32,
            "ulong" => U32,
            "longlong" => I64,
            "ulonglong" => U64,
            "size_t" | "uintptr_t" if small_int => U16,
            "ptrdiff_t" | "intptr_t" if small_int => I16,
            "size_t" | "uintptr_t" => return Ok(Some(self.address_type(false))),
            "ptrdiff_t" | "intptr_t" => return Ok(Some(self.address_type(true))),
            "float" => R32,
            "double" | "long_double" if arch == "avr" => R32,
            "double" => R64,
            "long_double"
                if (windows && (compiler == "msvc" || arm64))
                    || (apple && arm64)
                    || arm32
                    || arch == "msp430" =>
            {
                R64
            }
            "long_double" => {
                return Err(Error::new(pos, "c_long_double is not supported for this target ABI")
                    .help("use a C wrapper with an explicit double signature if its precision is sufficient"));
            }
            "void" => return Err(Error::new(pos, "c_void is only valid as a function result")),
            _ => return Ok(None),
        };
        Ok(Some(Ty::Scalar(code)))
    }

    pub(super) fn function_result(
        &self,
        spec: Option<&TypeName>,
        scope: &super::Scope,
        pos: Pos,
    ) -> Result<Ty> {
        match spec {
            None => Ok(Ty::Void),
            Some(spec)
                if spec.name == "c_void"
                    && spec.args.is_empty()
                    && spec.pointers == 0
                    && spec.dimensions.is_empty() =>
            {
                Ok(Ty::Void)
            }
            Some(spec) => self.resolve_type(spec, scope, pos, false),
        }
    }
}
