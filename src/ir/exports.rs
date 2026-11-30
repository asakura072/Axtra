use super::Function;
use crate::abi::*;
use std::collections::BTreeSet;
use std::fmt::Write;

pub(super) fn c_type(ty: u32) -> String {
    if ty == R32 {
        "float".into()
    } else {
        super::native::llvm_type(ty)
    }
}

pub(super) fn extension(ty: u32) -> &'static str {
    match ty {
        I8 | I16 => "signext ",
        BOOL | U8 | U16 => "zeroext ",
        _ => "",
    }
}

pub(super) fn write(
    out: &mut String,
    runtime: &mut BTreeSet<&'static str>,
    functions: &[Function],
    parameters: &[Vec<u32>],
    results: &[u32],
    random: bool,
    dll_export: bool,
) {
    out.push_str("declare ptr @ax_library_enter()\ndeclare void @ax_library_leave(ptr)\n");
    runtime.extend(["ax_library_enter", "ax_library_leave", "ax_finish"]);
    let mut box_argument = false;
    let mut unbox_result = false;
    for fun in functions {
        let Some(name) = &fun.export else { continue };
        let id = fun.id;
        let declared = fun.result_type;
        let c_result = if declared == 0 {
            "void".into()
        } else {
            c_type(declared)
        };
        let c_params = fun
            .arg_types
            .iter()
            .enumerate()
            .map(|(i, &ty)| format!("{} {}%p{i}", c_type(ty), extension(ty)))
            .collect::<Vec<_>>()
            .join(", ");
        let linkage = if dll_export { "dllexport " } else { "" };
        writeln!(
            out,
            "define {linkage}{}{c_result} @{name}({c_params}) {{",
            extension(declared)
        )
        .unwrap();
        out.push_str("entry:\n  %previous = call ptr @ax_library_enter()\n");
        if random {
            out.push_str("  call void @ax_init_random()\n");
        }
        let mut args = Vec::new();
        for (index, (&ty, &internal)) in fun.arg_types.iter().zip(&parameters[id]).enumerate() {
            let llvm = super::native::llvm_type(ty);
            let mut value = format!("%p{index}");
            if ty == R32 {
                writeln!(out, "  %wide{index} = fpext float {value} to double").unwrap();
                value = format!("%wide{index}");
            }
            if internal != 0 {
                args.push(format!("{llvm} {value}"));
                continue;
            }
            box_argument = true;
            if native_real(ty) {
                writeln!(out, "  %bits{index} = bitcast double {value} to i64").unwrap();
                value = format!("%bits{index}");
            } else if llvm != "i64" {
                let extend = if (I8..=I64).contains(&ty) {
                    "sext"
                } else {
                    "zext"
                };
                writeln!(out, "  %bits{index} = {extend} {llvm} {value} to i64").unwrap();
                value = format!("%bits{index}");
            }
            writeln!(
                out,
                "  %boxed{index} = call i64 @ax_box_native(i64 {value}, i32 {ty})"
            )
            .unwrap();
            args.push(format!("i64 %boxed{index}"));
        }
        let result = results[id];
        let internal = if result == 0 {
            "i64".into()
        } else {
            super::native::llvm_type(result)
        };
        writeln!(
            out,
            "  %value = call {internal} @ax_f{id}({})",
            args.join(", ")
        )
        .unwrap();
        let mut value = "%value";
        if declared != 0 && result == 0 {
            unbox_result = true;
            out.push_str(&format!(
                "  %bits = call i64 @ax_library_unbox(i64 %value, i32 {declared})\n"
            ));
            value = "%bits";
            if native_real(declared) {
                out.push_str("  %real = bitcast i64 %bits to double\n");
                value = "%real";
            } else if c_result != "i64" {
                writeln!(out, "  %narrow = trunc i64 %bits to {c_result}").unwrap();
                value = "%narrow";
            }
        }
        if declared == R32 {
            writeln!(out, "  %single = fptrunc double {value} to float").unwrap();
            value = "%single";
        }
        out.push_str(
            "  %status = call i32 @ax_finish()\n  call void @ax_library_leave(ptr %previous)\n",
        );
        if declared == 0 {
            out.push_str("  ret void\n}\n");
        } else {
            out.push_str("  %failed = icmp ne i32 %status, 0\n");
            writeln!(out, "  %return = select i1 %failed, {c_result} zeroinitializer, {c_result} {value}\n  ret {c_result} %return\n}}").unwrap();
        }
    }
    if box_argument && runtime.insert("ax_box_native") {
        out.push_str("declare i64 @ax_box_native(i64, i32)\n");
    }
    if unbox_result {
        out.push_str("declare i64 @ax_library_unbox(i64, i32)\n");
        runtime.insert("ax_library_unbox");
    }
}
