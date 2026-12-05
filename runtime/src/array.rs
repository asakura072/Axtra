use super::*;

fn index_fault() -> Fault {
    Fault::new("IndexError", "array index is out of range")
}

fn sort_fault() -> Fault {
    Fault::new(
        "ValueError",
        "sort requires mutually orderable scalar elements",
    )
}

impl State {
    fn array_index(&self, index: Handle) -> FaultResult<usize> {
        if matches!(self.value(index), Some(Value::Number(Number::Fixed(_)))) {
            self.fixed_index(index)
        } else {
            self.index(index)
        }
    }

    fn array_items_mut(&mut self, array: Handle) -> FaultResult<&mut Vec<Handle>> {
        let entry = array
            .checked_sub(1)
            .and_then(|index| self.values.get_mut(index as usize));
        let Some(Some(Value::Array { values, .. })) = entry else {
            return Err(Fault::new("ValueError", "expected an array"));
        };
        Ok(Rc::make_mut(values))
    }

    pub(super) fn insert_array_item(
        &mut self,
        array: Handle,
        index: Handle,
        value: Handle,
    ) -> FaultResult<Handle> {
        let index = self.array_index(index)?;
        let (items, bound, _) = self.array(array)?;
        if bound.is_some() {
            return Err(Fault::new("ValueError", "insert requires a dynamic array"));
        }
        if index > items.len() {
            return Err(index_fault());
        }
        let value = self.own_value(value);
        self.array_items_mut(array)?.insert(index, value);
        Ok(array)
    }

    pub(super) fn remove_array_item(
        &mut self,
        array: Handle,
        index: Handle,
    ) -> FaultResult<Handle> {
        let index = self.array_index(index)?;
        let (items, bound, _) = self.array(array)?;
        if bound.is_some() {
            return Err(Fault::new("ValueError", "remove requires a dynamic array"));
        }
        if index >= items.len() {
            return Err(index_fault());
        }
        Ok(self.array_items_mut(array)?.remove(index))
    }

    pub(super) fn swap_array_items(
        &mut self,
        array: Handle,
        i: Handle,
        j: Handle,
    ) -> FaultResult<Handle> {
        let i = self.array_index(i)?;
        let j = self.array_index(j)?;
        let (items, _, _) = self.array(array)?;
        if i >= items.len() || j >= items.len() {
            return Err(index_fault());
        }
        if i != j {
            self.array_items_mut(array)?.swap(i, j);
        }
        Ok(array)
    }

    fn sort_order(&self, a: Handle, b: Handle) -> Option<Ordering> {
        let values = (self.value(a), self.value(b));
        match values {
            (Some(Value::Number(Number::Fixed(_))), Some(Value::Number(Number::Fixed(_)))) => {
                self.compare_fixed(a, b)
            }
            (
                Some(Value::Number(Number::Float(a, _))),
                Some(Value::Number(Number::Float(b, _))),
            ) => a.partial_cmp(b),
            (Some(Value::Enum { .. }), _) | (_, Some(Value::Enum { .. })) => None,
            _ => self.compare(a, b),
        }
    }

    pub(super) fn sort_array(&mut self, array: Handle) -> FaultResult<Handle> {
        let (items, bound, zero) = self.array(array)?;
        if let Some(&first) = items.first()
            && items.iter().any(|&item| {
                self.sort_order(item, item).is_none() || self.sort_order(first, item).is_none()
            })
        {
            return Err(sort_fault());
        }
        let mut values = items.to_vec();
        values.sort_by(|&a, &b| self.sort_order(a, b).expect("compatible scalar values"));
        Ok(self.allocate(Value::Array {
            values: Rc::new(values),
            bound,
            zero,
        }))
    }
}
