use super::*;

const CONTROL: Ty = Ty::Scalar(GUI_CONTROL);
const REAL: Ty = Ty::Scalar(R64);

#[derive(Default)]
pub(super) struct Pending {
    properties: Vec<Property>,
    handlers: Vec<Handler>,
    windows: bool,
    dimension: Option<(Arg, &'static str)>,
    builds: Vec<(Arg, Stmt)>,
    parent: Option<Arg>,
}

struct Property {
    component: Arg,
    parent: Arg,
    name: String,
    values: Vec<Expr>,
    binding: bool,
}

#[derive(Clone)]
struct Handler {
    id: i32,
    pos: Pos,
    name: String,
    parameters: Vec<String>,
    body: Vec<Stmt>,
    scope: Option<Scope>,
    captures: Vec<Slot>,
}

fn property_type(name: &str) -> Option<Ty> {
    Some(match name {
        "text" | "title" | "font" | "background" | "color" | "border_color" => STR_T,
        "x" | "y" | "width" | "height" | "font_size" | "border_width" | "radius" | "opacity" => REAL,
        "visible" | "enabled" | "readonly" | "checked" => BOOL_T,
        "value" | "selected" => INT_T,
        "items" => Ty::Array(Box::new(STR_T), None),
        _ => return None,
    })
}

fn event_types(name: &str) -> Option<&'static [Ty]> {
    Some(match name {
        "click" | "doubleclick" | "change" | "close" | "focus" | "blur" | "mouseenter" | "mouseleave" => &[],
        "keydown" | "keyup" => &[STR_T],
        "mousemove" | "resize" | "scroll" => &[INT_T, INT_T],
        _ => return None,
    })
}

fn live_dimension(expr: &Expr) -> bool {
    match &expr.kind {
        ast::ExprKind::Field(..) | ast::ExprKind::Call(..) => true,
        ast::ExprKind::Binary(_, left, right) => live_dimension(left) || live_dimension(right),
        ast::ExprKind::Group(inner) | ast::ExprKind::Unary(_, inner) => live_dimension(inner),
        _ => false,
    }
}

impl Compiler {
    pub(super) fn declare_gui(&mut self, l: &mut Lower, env: &mut Scope, component: &ast::GuiComponent, global: bool) -> Result<()> {
        if !global || !l.entry {
            return Err(Error::new(component.pos, "a window or dialog declaration belongs at file scope"));
        }
        l.gui.windows = true;
        self.create_gui(l, env, component, 0.into(), None, true)
    }

    pub(super) fn construct_gui(&mut self, l: &mut Lower, env: &mut Scope, component: &ast::GuiComponent, parent: Option<&Expr>, index: Option<&Expr>) -> Result<()> {
        if !l.entry || matches!(component.kind.as_str(), "window" | "dialog") {
            return Err(Error::new(component.pos, "child components are constructed in the GUI entry scope"));
        }
        let parent = if let Some(parent) = parent {
            let value = self.expression(l, env, parent, Some(&CONTROL))?;
            self.convert(l, env, value, &CONTROL, parent.pos, false)?.arg
        } else {
            l.gui.parent.ok_or_else(|| Error::new(component.pos, "a constructed component requires a parent"))?
        };
        let properties = l.gui.properties.len();
        let builds = l.gui.builds.len();
        self.create_gui(l, env, component, parent, index, false)?;
        let properties = l.gui.properties.split_off(properties);
        self.apply_gui_properties(l, env, &properties, false)?;
        let builds = l.gui.builds.split_off(builds);
        self.run_gui_builds(l, env, builds)
    }

    fn run_gui_builds(&mut self, l: &mut Lower, env: &Scope, builds: Vec<(Arg, Stmt)>) -> Result<()> {
        let previous = l.gui.parent;
        for (parent, statement) in builds {
            l.gui.parent = Some(parent);
            self.lower_block(l, &mut env.clone(), &[statement], false)?;
        }
        l.gui.parent = previous;
        Ok(())
    }

    fn gui_arrays(&mut self, l: &mut Lower, env: &mut Scope, statement: &Stmt, global: bool) -> Result<()> {
        use ast::StmtKind;
        match &statement.kind {
            StmtKind::GuiCreate(component, _, Some(_)) => {
                let ty = Ty::Array(Box::new(CONTROL), None);
                if let Some(existing) = env.vars.get(&component.name) {
                    if existing.ty != ty { return Err(Error::new(component.pos, "indexed component name conflicts with another binding")); }
                } else {
                    let value = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ty.clone());
                    self.bind_value(l, env, &component.name, Some(value), Some(ty), Binding::Val, component.pos, global);
                    self.warnings[env.vars[&component.name].warning].used = true;
                }
            }
            StmtKind::For(_, _, body) | StmtKind::ThreePartFor { body, .. } => {
                for statement in body { self.gui_arrays(l, env, statement, global)?; }
            }
            StmtKind::If(branches, fallback) => {
                for statement in branches.iter().flat_map(|(_, body)| body).chain(fallback) {
                    self.gui_arrays(l, env, statement, global)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn create_gui(&mut self, l: &mut Lower, env: &mut Scope, component: &ast::GuiComponent, parent: Arg, index: Option<&Expr>, global: bool) -> Result<()> {
        let pos = component.pos;
        if component.name == "std" || builtin(&component.name) {
            return Err(Error::new(pos, format!("{} is reserved", component.name)));
        }
        if index.is_none() && !component.name.is_empty() && env.names.contains_key(&component.name) {
            return Err(Error::new(pos, format!("duplicate component name {}", component.name)));
        }
        let value = l.value(GUI_CREATE, [parent, 0.into(), 0.into()], &component.kind, CONTROL);
        let handle = if let Some(index) = index {
            let statement = Stmt { pos, kind: ast::StmtKind::GuiCreate(component.clone(), None, Some(index.clone())) };
            self.gui_arrays(l, env, &statement, global)?;
            let array = env.vars[&component.name].slot;
            let offset = self.expression(l, env, index, None)?;
            if !offset.ty.integer() { return Err(Error::new(index.pos, "a component index must be an integer")); }
            l.value(GUI_INDEX_SET, [array.into(), offset.arg, value.arg], "", Ty::Void);
            value.arg
        } else if component.name.is_empty() {
            value.arg
        } else {
            self.bind_value(l, env, &component.name, Some(value), Some(CONTROL), Binding::Val, pos, global);
            let binding = &env.vars[&component.name];
            self.warnings[binding.warning].used = true;
            binding.slot.into()
        };
        for member in &component.members {
            match member {
                ast::GuiMember::Child(child) => self.create_gui(l, env, child, handle, None, global)?,
                ast::GuiMember::Build(statement) => {
                    self.gui_arrays(l, env, statement, global)?;
                    l.gui.builds.push((handle, statement.clone()));
                }
                ast::GuiMember::Property { name, values, binding } => l.gui.properties.push(Property {
                    component: handle, parent, name: name.clone(), values: values.clone(), binding: *binding,
                }),
                ast::GuiMember::Event { name, parameters, body } => {
                    let types = event_types(name).ok_or_else(|| Error::new(pos, format!("unsupported GUI event {name}")))?;
                    if !parameters.is_empty() && parameters.len() != types.len() {
                        return Err(Error::new(pos, format!("{name} supplies {} event parameters", types.len())));
                    }
                    let id = l.gui.handlers.len() as i32 + 1;
                    let mut captures = if global { vec![] } else {
                        env.vars.values().chain(env.hidden.values()).filter(|value| !value.slot.global && !value.maybe_uninit && value.consumed.is_none()).map(|value| value.slot).collect::<Vec<_>>()
                    };
                    captures.sort_by_key(|slot| slot.index);
                    captures.dedup();
                    let packed = if captures.is_empty() { 0.into() } else {
                        let array = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T);
                        for &slot in &captures { l.value(ARRAY_APPEND, [array.arg, slot.into(), 0.into()], "", Ty::Void); }
                        array.arg
                    };
                    l.value(GUI_LISTEN, [handle, (id as u64).into(), packed], name, Ty::Void);
                    l.gui.handlers.push(Handler { id, pos, name: name.clone(), parameters: parameters.clone(), body: body.clone(), scope: (!global).then(|| env.clone()), captures });
                }
            }
        }
        Ok(())
    }

    pub(super) fn gui_get(&self, l: &mut Lower, component: Arg, member: &str, pos: Pos) -> Result<Value> {
        let ty = property_type(member).ok_or_else(|| Error::new(pos, format!("unknown GUI property {member}")))?;
        Ok(l.value(GUI_GET, [component, 0.into(), 0.into()], member, ty))
    }

    pub(super) fn set_gui_property(&mut self, l: &mut Lower, env: &mut Scope, place: &Expr, op: &str, rhs: Option<&Expr>) -> Result<bool> {
        let ast::ExprKind::Field(base, name) = &place.kind else { return Ok(false) };
        if self.obvious_type(env, base) != Some(CONTROL) {
            return Ok(false);
        }
        let Some(source) = rhs.filter(|_| op == "=") else {
            return Err(Error::new(place.pos, "assign GUI properties with ="));
        };
        let component = self.expression(l, env, base, None)?;
        self.gui_property(l, env, component.arg, name, source)?;
        Ok(true)
    }

    fn gui_property(&mut self, l: &mut Lower, env: &mut Scope, component: Arg, name: &str, source: &Expr) -> Result<()> {
        let ty = property_type(name).ok_or_else(|| Error::new(source.pos, format!("unknown GUI property {name}")))?;
        let value = self.expression(l, env, source, Some(&ty))?;
        let value = self.convert(l, env, value, &ty, source.pos, false)?;
        l.value(GUI_SET, [component, value.arg, 0.into()], name, Ty::Void);
        Ok(())
    }

    pub(super) fn gui_percent(&mut self, l: &mut Lower, env: &mut Scope, args: &[Expr], pos: Pos) -> Result<Value> {
        let Some((parent, dimension)) = l.gui.dimension else {
            return Err(Error::new(pos, "GUI percentages belong in a position or size"));
        };
        let parent = if matches!(parent, Arg::Const(0)) {
            return Err(Error::new(pos, "a percentage requires a parent component"));
        } else {
            self.gui_get(l, parent, dimension, pos)?
        };
        let part = self.expression(l, env, &args[0], Some(&REAL))?;
        let part = self.convert(l, env, part, &REAL, pos, false)?;
        let hundred = self.literal(l, env, REAL, "100", pos)?;
        let part = self.binary(l, env, "/", part, hundred, None, pos)?;
        self.binary(l, env, "*", parent, part, None, pos)
    }

    fn apply_gui_properties(&mut self, l: &mut Lower, env: &Scope, props: &[Property], refresh: bool) -> Result<()> {
        for property in props {
            let mut scope = env.clone();
            if matches!(property.name.as_str(), "pos" | "size") {
                let names = if property.name == "pos" { ["x", "y"] } else { ["width", "height"] };
                for (i, (name, source)) in names.into_iter().zip(&property.values).enumerate() {
                    if matches!(&source.kind, ast::ExprKind::Name(name) if name == "auto") {
                        l.value(GUI_SET, [property.component, 0.into(), 0.into()], name, Ty::Void);
                    } else if !refresh || property.binding || live_dimension(source) {
                        l.gui.dimension = Some((property.parent, ["width", "height"][i]));
                        self.gui_property(l, &mut scope, property.component, name, source)?;
                        l.gui.dimension = None;
                    }
                }
            } else if !refresh || property.binding {
                self.gui_property(l, &mut scope, property.component, &property.name, &property.values[0])?;
            }
        }
        Ok(())
    }

    pub(super) fn finish_gui(&mut self, l: &mut Lower, env: &Scope) -> Result<()> {
        if !l.gui.windows {
            return Ok(());
        }
        let properties = std::mem::take(&mut l.gui.properties);
        self.apply_gui_properties(l, env, &properties, false)?;
        let builds = std::mem::take(&mut l.gui.builds);
        self.run_gui_builds(l, env, builds)?;
        let poll = l.block();
        let active = l.block();
        let refresh = l.block();
        let done = l.block();
        l.jump(poll);
        l.start(poll);
        let event = l.value(GUI_POLL, [0.into(); 3], "", INT_T);
        let stop = l.value(FIXED_LITERAL, [u64::from(I32).into(), 0.into(), 0.into()], "-1", INT_T);
        let end = l.value(COMPARE_FIXED, [event.arg, stop.arg, 0.into()], "==", BOOL_T);
        l.fork(end.arg, done, active);
        l.start(active);
        let mut index = 0;
        while index < l.gui.handlers.len() {
            let handler = l.gui.handlers[index].clone();
            index += 1;
            let take = l.block();
            let rest = l.block();
            let id = self.literal(l, env, INT_T, &handler.id.to_string(), handler.pos)?;
            let matches = l.value(COMPARE_FIXED, [event.arg, id.arg, 0.into()], "==", BOOL_T);
            l.fork(matches.arg, take, rest);
            l.start(take);
            let mut scope = handler.scope.unwrap_or_else(|| env.clone());
            for (i, slot) in handler.captures.into_iter().enumerate() {
                let ty = scope.vars.values().chain(scope.hidden.values()).find(|value| value.slot == slot).unwrap().ty.clone();
                let captured = l.value(GUI_CAPTURE, [(i as u64).into(), 0.into(), 0.into()], "", ty);
                l.set(slot, captured.arg);
            }
            for (index, (name, ty)) in handler.parameters.iter().zip(event_types(&handler.name).unwrap()).enumerate() {
                self.binding_name(name, &scope, handler.pos)?;
                let value = l.value(GUI_EVENT_ARG, [(index as u64).into(), 0.into(), 0.into()], "", ty.clone());
                self.bind_value(l, &mut scope, name, Some(value), Some(ty.clone()), Binding::Val, handler.pos, false);
            }
            self.lower_block(l, &mut scope, &handler.body, false)?;
            l.jump(refresh);
            l.start(rest);
        }
        l.jump(refresh);
        l.start(refresh);
        self.apply_gui_properties(l, env, &properties, true)?;
        l.jump(poll);
        l.start(done);
        Ok(())
    }
}
