use super::*;
use crate::ast::{CliField, CliKind, ExprKind as E};
use std::fmt::Write as _;

#[derive(Clone)]
struct Parameter {
    name: String,
    kind: CliKind,
    ty: Ty,
    required: bool,
    default: Option<Expr>,
}

#[derive(Clone)]
pub(super) struct Configuration {
    parameters: Vec<Parameter>,
    fields: HashMap<String, usize>,
    schema: String,
    precision: u64,
}

fn cli_type(ty: &Ty) -> bool {
    matches!(ty.code(), STR | BOOL | CHAR) || ty.numeric()
}

impl Compiler {
    pub(super) fn declare_cli(
        &mut self,
        env: &Scope,
        name: &str,
        fields: &[CliField],
        pos: Pos,
        global: bool,
    ) -> Result<()> {
        if !global {
            return Err(Error::new(
                pos,
                "CLI configurations must be declared at file scope",
            ));
        }
        if !type_name(name) {
            return Err(Error::new(
                pos,
                "args configuration names must start with a capital letter",
            ));
        }
        let key = env.own_type(name);
        if scalar(name).is_some()
            || self.records.contains_key(&key)
            || self.enums.contains_key(&key)
        {
            return Err(Error::new(
                pos,
                format!("duplicate CLI configuration name {name}"),
            ));
        }
        let mut config = Configuration {
            parameters: Vec::with_capacity(fields.len()),
            fields: HashMap::with_capacity(fields.len()),
            schema: String::new(),
            precision: env.precision,
        };
        let mut shorts = BTreeSet::new();
        let mut optional_position = false;
        for field in fields {
            let pos = field.pos;
            if !field.name.starts_with(|c: char| c.is_ascii_lowercase())
                || !field
                    .name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            {
                return Err(Error::new(pos, "CLI field names use ASCII snake_case"));
            }
            if config
                .fields
                .insert(field.name.clone(), config.parameters.len())
                .is_some()
            {
                return Err(Error::new(
                    pos,
                    format!("duplicate CLI field {}", field.name),
                ));
            }
            if let Some(short) = field.short {
                if field.kind == CliKind::Argument {
                    return Err(Error::new(
                        pos,
                        "a positional argument cannot have a short name",
                    ));
                }
                if !shorts.insert(short) {
                    return Err(Error::new(pos, format!("duplicate short option -{short}")));
                }
            }
            if field.required && field.default.is_some() {
                return Err(Error::new(pos, "required CLI fields cannot have a default"));
            }
            if field.kind == CliKind::Argument {
                if optional_position && field.required {
                    return Err(Error::new(
                        pos,
                        "required positional arguments must precede optional ones",
                    ));
                }
                optional_position |= !field.required;
            }
            let ty = match (&field.ty, field.kind) {
                (None, CliKind::Flag) => BOOL_T,
                (Some(spec), _) => self.resolve_type(spec, env, pos, false)?,
                _ => return Err(Error::new(pos, "a CLI argument or option needs a type")),
            };
            if !cli_type(&ty) || field.kind == CliKind::Flag && ty != BOOL_T {
                return Err(Error::new(
                    pos,
                    "CLI fields need a scalar value type and flags need bool",
                ));
            }
            let context = self.context(&ty, env, pos)?;
            if let Some(default) = &field.default {
                if !super::expr::cli_literal(default)? {
                    return Err(Error::new(
                        default.pos,
                        "CLI defaults must be static literals",
                    ));
                }
                let mut scope = Scope {
                    precision: env.precision,
                    ..Scope::default()
                };
                let mut scratch = Lower::new(0, Ty::Void, self.types.clone());
                let value = self.expression(&mut scratch, &mut scope, default, Some(&ty))?;
                self.convert(&mut scratch, &scope, value, &ty, default.pos, false)?;
            }
            let kind = match field.kind {
                CliKind::Argument => 'a',
                CliKind::Option => 'o',
                CliKind::Flag => 'f',
            };
            let short = field.short.map_or_else(String::new, |c| c.to_string());
            writeln!(
                config.schema,
                "{kind}{}{}\t{short}\t{context}\t{}",
                u8::from(field.required),
                u8::from(field.default.is_some()),
                field.name,
            )
            .unwrap();
            config.parameters.push(Parameter {
                name: field.name.clone(),
                kind: field.kind,
                ty,
                required: field.required,
                default: field.default.clone(),
            });
        }
        self.cli_configs.insert(key, config);
        Ok(())
    }

    pub(super) fn parse_cli(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        if let [_, extra, ..] = args {
            return Err(Error::new(
                extra.pos,
                "parse_args accepts only a CLI configuration name",
            ));
        }
        let [config] = args else {
            return Err(Error::new(
                pos,
                "parse_args expects a named CLI configuration",
            ));
        };
        let config = match &config.kind {
            E::NamedArgument(name, value) if name == "config" => value.as_ref(),
            E::NamedArgument(name, _) => {
                return Err(Error::new(
                    config.pos,
                    format!("parse_args has no parameter named {name}"),
                ));
            }
            _ => config,
        };
        let E::Name(name) = &config.kind else {
            return Err(Error::new(
                config.pos,
                "parse_args expects a named CLI configuration",
            ));
        };
        if env.names.contains_key(name) {
            return Err(Error::new(
                config.pos,
                format!("CLI configuration {name} is shadowed"),
            ));
        }
        let key = env.own_type(name);
        let config =
            self.cli_configs.get(&key).cloned().ok_or_else(|| {
                Error::new(config.pos, format!("unknown CLI configuration {name}"))
            })?;
        let mut defaults = Arg::Const(0);
        let mut defaults_scope = Scope {
            precision: config.precision,
            ..Scope::default()
        };
        for param in &config.parameters {
            if let Some(expr) = &param.default {
                if matches!(defaults, Arg::Const(0)) {
                    defaults = l
                        .value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T)
                        .arg;
                }
                let value = self.expression(l, &mut defaults_scope, expr, Some(&param.ty))?;
                let value = self.convert(l, &defaults_scope, value, &param.ty, expr.pos, false)?;
                l.value(ARRAY_APPEND, [defaults, value.arg, 0.into()], "", Ty::Void);
            }
        }
        Ok(l.value(
            CLI_PARSE_PROCESS,
            [0.into(), defaults, 0.into()],
            config.schema,
            Ty::CliArgs(key),
        ))
    }

    fn cli_member(&self, config: &str, name: &str, pos: Pos) -> Result<(usize, &Parameter)> {
        let config = &self.cli_configs[config];
        config
            .fields
            .get(name)
            .map(|&i| (i, &config.parameters[i]))
            .ok_or_else(|| Error::new(pos, format!("unknown CLI field {name}")))
    }

    pub(super) fn cli_field(
        &self,
        l: &mut Lower,
        value: Value,
        name: &str,
        property: u64,
        pos: Pos,
    ) -> Result<Value> {
        let Ty::CliArgs(config) = &value.ty else {
            unreachable!()
        };
        let (index, field) = self.cli_member(config, name, pos)?;
        let ty = if property == 2 {
            BOOL_T
        } else {
            field.ty.clone()
        };
        Ok(l.value(
            CLI_GET,
            [value.arg, (index as u64).into(), property.into()],
            "",
            ty,
        ))
    }

    pub(super) fn set_cli_default(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        place: &Expr,
        op: &str,
        rhs: Option<&Expr>,
    ) -> Result<bool> {
        let E::Field(member, property) = &place.kind else {
            return Ok(false);
        };
        let E::Field(root, field) = &member.kind else {
            return Ok(false);
        };
        let E::Name(name) = &root.kind else {
            return Ok(false);
        };
        let Some(var) = env
            .vars
            .get(name)
            .filter(|_| env.names.get(name) == Some(&NameSource::Value))
        else {
            return Ok(false);
        };
        let Ty::CliArgs(config) = &var.ty else {
            return Ok(false);
        };
        if property != "default" || op != "=" {
            return Err(Error::new(
                place.pos,
                "CLI properties can only be assigned with .default = value",
            ));
        }
        if var.binding == Binding::Fin {
            return Err(Error::new(place.pos, "cannot change a fin CLI result"));
        }
        let slot = var.slot;
        let (index, parameter) = self.cli_member(config, field, member.pos)?;
        if parameter.required || parameter.kind == CliKind::Flag {
            return Err(Error::new(
                member.pos,
                format!("{} cannot have a derived default", parameter.name),
            ));
        }
        let ty = parameter.ty.clone();
        let value = self.expression(l, env, root, None)?;
        let expr = rhs.expect("assignment value");
        let default = self.expression(l, env, expr, Some(&ty))?;
        let default = self.convert(l, env, default, &ty, expr.pos, false)?;
        let next = l.value(
            CLI_DEFAULT,
            [value.arg, (index as u64).into(), default.arg],
            "",
            value.ty,
        );
        l.set(slot, next.arg);
        Ok(true)
    }
}
