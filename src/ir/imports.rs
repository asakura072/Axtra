use super::{Function, Writer, exports, native};
use crate::abi::{R32, native_real};
use crate::ast::{ForeignImport, ForeignSource};
use std::fmt::Write;

pub(super) fn write(writer: &mut Writer, function: &Function, import: &ForeignImport) {
    let loader = if let ForeignSource::Library(name) = &import.source {
        writer.uses_dll = true;
        Some((writer.string(name), writer.string(&import.symbol)))
    } else {
        None
    };
    let id = function.id;
    let kinds = &writer.native_parameters[id];
    let result = writer.native_results[id];
    let internal_result = if result == 0 {
        "i64".into()
    } else {
        native::llvm_type(result)
    };
    let parameters = kinds
        .iter()
        .enumerate()
        .map(|(index, &ty)| {
            let llvm = if ty == 0 {
                "i64".into()
            } else {
                native::llvm_type(ty)
            };
            format!("{llvm} %a{index}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    if loader.is_none() {
        let c_parameters = function.arg_types.iter()
            .map(|&ty| format!("{} {}", exports::c_type(ty), exports::extension(ty)))
            .collect::<Vec<_>>()
            .join(", ");
        let c_result = if result == 0 { "void".into() } else { exports::c_type(result) };
        writer.c_declarations.insert(format!("declare {}{c_result} @{}({c_parameters})",
            exports::extension(result), import.symbol));
    }
    let out = &mut writer.lines;
    if loader.is_some() {
        writeln!(out, "@ax_dll{id} = internal global ptr null, align 8").unwrap();
    }
    writeln!(
        out,
        "define internal {internal_result} @ax_f{id}({parameters}) {{\nentry:"
    )
    .unwrap();

    let mut args = Vec::new();
    let mut boxed = false;
    for (index, (&declared, &kind)) in function.arg_types.iter().zip(kinds).enumerate() {
        let llvm = native::llvm_type(declared);
        let mut value = format!("%a{index}");
        if kind == 0 {
            boxed = true;
            writeln!(
                out,
                "  %bits{index} = call i64 @ax_dll_argument(i64 {value}, i32 {declared})"
            )
            .unwrap();
            value = format!("%bits{index}");
            if native_real(declared) {
                writeln!(out, "  %scalar{index} = bitcast i64 {value} to double").unwrap();
                value = format!("%scalar{index}");
            } else if llvm != "i64" {
                writeln!(out, "  %scalar{index} = trunc i64 {value} to {llvm}").unwrap();
                value = format!("%scalar{index}");
            }
        }
        if declared == R32 {
            writeln!(out, "  %single{index} = fptrunc double {value} to float").unwrap();
            value = format!("%single{index}");
        }
        args.push(format!(
            "{} {}{value}",
            exports::c_type(declared),
            exports::extension(declared)
        ));
    }
    writer.unboxes_dll_args |= boxed;
    if boxed {
        out.push_str("  %pending = call i32 @ax_pending()\n  %invalid = icmp ne i32 %pending, 0\n  br i1 %invalid, label %failed, label %lookup\nlookup:\n");
    }
    let callee = if let Some((library, symbol)) = loader {
        let fast_block = if boxed { "lookup" } else { "entry" };
        writeln!(
            out,
            "  %cached = load atomic ptr, ptr @ax_dll{id} acquire, align 8\n\
        \x20 %warm = icmp ne ptr %cached, null\n\
        \x20 br i1 %warm, label %invoke, label %resolve\nresolve:\n\
        \x20 %resolved = call ptr @ax_load_dll({library}, {symbol})\n\
        \x20 %found = icmp ne ptr %resolved, null\n\
        \x20 br i1 %found, label %publish, label %failed\npublish:\n\
        \x20 store atomic ptr %resolved, ptr @ax_dll{id} release, align 8\n\
        \x20 br label %invoke\ninvoke:\n\
        \x20 %callee = phi ptr [ %cached, %{fast_block} ], [ %resolved, %publish ]"
        )
        .unwrap();
        "%callee".to_owned()
    } else {
        format!("@{}", import.symbol)
    };

    let args = args.join(", ");
    if result == 0 {
        writeln!(out, "  call void {callee}({args})\n  ret i64 0").unwrap();
    } else {
        let llvm = exports::c_type(result);
        writeln!(
            out,
            "  %value = call {}{llvm} {callee}({args})",
            exports::extension(result)
        )
        .unwrap();
        if result == R32 {
            out.push_str("  %wide = fpext float %value to double\n  ret double %wide\n");
        } else {
            writeln!(out, "  ret {llvm} %value").unwrap();
        }
    }
    writeln!(
        out,
        "failed:\n  ret {internal_result} zeroinitializer\n}}\n"
    )
    .unwrap();
}
