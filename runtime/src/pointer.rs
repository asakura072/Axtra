use super::*;
use std::collections::HashMap;

#[derive(Clone, Eq, PartialEq)]
enum Selector {
    Field(String),
    Index(usize),
}

#[derive(Eq, PartialEq)]
struct Place {
    path: Vec<Selector>,
    array: bool,
    ty: u32,
}

#[derive(Clone)]
#[repr(align(16))]
struct Aligned {
    _bytes: [u8; 16],
}

pub(super) struct Region {
    place: Place,
    bytes: Vec<Aligned>,
    len: usize,
}

pub(super) type Regions = HashMap<(usize, usize), Vec<Region>>;

fn width(ty: u32) -> usize {
    match ty {
        NATIVE_POINTER => std::mem::size_of::<usize>(),
        BOOL => 1,
        CHAR | R32 => 4,
        R64 => 8,
        _ => {
            number::int_width(ty)
                .expect("native pointer element type")
                .0
                / 8
        }
    }
}

fn address_fault() -> Fault {
    Fault::new("ValueError", "invalid pointer address or alignment")
}

fn offset_fault() -> Fault {
    Fault::new("ValueError", "pointer offset or distance is out of range")
}

impl Region {
    fn new(place: Place) -> Self {
        Self {
            place,
            bytes: Vec::new(),
            len: 0,
        }
    }

    fn address(&mut self, index: usize) -> usize {
        self.bytes
            .as_mut_ptr()
            .cast::<u8>()
            .wrapping_add(index * width(self.place.ty)) as usize
    }

    fn update(&mut self, state: &State, root: Handle) -> FaultResult<()> {
        let value = state.select(root, &self.place.path)?;
        if value == 0 && self.place.ty != NATIVE_POINTER {
            return Err(address_fault());
        }
        let values = if self.place.array {
            state.array(value)?.0.as_slice()
        } else {
            std::slice::from_ref(&value)
        };
        let size = width(self.place.ty);
        if self.len != values.len() {
            self.bytes = vec![Aligned { _bytes: [0; 16] }; (values.len() * size).div_ceil(16)];
            self.len = values.len();
        }
        for (index, &value) in values.iter().enumerate() {
            let bits = state.native_bits(value, self.place.ty)?;
            // The backing allocation has space and alignment for every element.
            unsafe { write_bits(self.address(index), size, bits) };
        }
        Ok(())
    }

    fn snapshot(&self, state: &mut State, root: Handle) -> FaultResult<Handle> {
        let read = |state: &mut State, index: usize| {
            let size = width(self.place.ty);
            let address = self.bytes.as_ptr().cast::<u8>().wrapping_add(index * size) as usize;
            // The region owns these initialized bytes.
            state.box_bits(unsafe { read_bits(address, size) }, self.place.ty)
        };
        let value = if self.place.array {
            let original = state.select(root, &self.place.path)?;
            let (_, bound, zero) = state.array(original)?;
            let values = (0..self.len)
                .map(|i| read(state, i))
                .collect::<FaultResult<Vec<_>>>()?;
            state.allocate(Value::Array {
                values: Rc::new(values),
                bound,
                zero,
            })
        } else {
            read(state, 0)?
        };
        state.replace(root, &self.place.path, value)
    }
}

unsafe fn read_bits(address: usize, size: usize) -> u128 {
    unsafe {
        match size {
            1 => (address as *const u8).read().into(),
            2 => (address as *const u16).read().into(),
            4 => (address as *const u32).read().into(),
            8 => (address as *const u64).read().into(),
            16 => (address as *const u128).read(),
            _ => unreachable!(),
        }
    }
}

unsafe fn write_bits(address: usize, size: usize, bits: u128) {
    unsafe {
        match size {
            1 => (address as *mut u8).write(bits as u8),
            2 => (address as *mut u16).write(bits as u16),
            4 => (address as *mut u32).write(bits as u32),
            8 => (address as *mut u64).write(bits as u64),
            16 => (address as *mut u128).write(bits),
            _ => unreachable!(),
        }
    }
}

impl State {
    fn pointer(&self, handle: Handle) -> FaultResult<usize> {
        match self.value(handle) {
            Some(Value::Pointer(address)) => Ok(*address),
            None if handle == 0 => Ok(0),
            _ => Err(address_fault()),
        }
    }

    fn box_pointer(&mut self, address: usize) -> Handle {
        if address == 0 {
            0
        } else {
            self.allocate(Value::Pointer(address))
        }
    }

    fn native_bits(&self, handle: Handle, ty: u32) -> FaultResult<u128> {
        if handle == 0 {
            return Ok(0);
        }
        match ty {
            NATIVE_POINTER => Ok(self.pointer(handle)? as u128),
            R32 => Ok((self.native_real(handle)?.0 as f32).to_bits().into()),
            R64 => Ok(self.native_real(handle)?.0.to_bits().into()),
            BOOL => Ok(u128::from(self.boolean(handle))),
            CHAR => match self.value(handle) {
                Some(Value::Char(value)) => Ok(u128::from(u32::from(*value))),
                _ => Err(address_fault()),
            },
            _ => Ok(self.fixed(handle)?.bits),
        }
    }

    fn box_bits(&mut self, bits: u128, ty: u32) -> FaultResult<Handle> {
        let value = match ty {
            NATIVE_POINTER => return Ok(self.box_pointer(bits as usize)),
            R32 => Value::Number(Number::Float(f32::from_bits(bits as u32).into(), R32)),
            R64 => Value::Number(Number::Float(f64::from_bits(bits as u64), R64)),
            BOOL => Value::Bool(bits != 0),
            CHAR => Value::Char(char::from_u32(bits as u32).ok_or_else(address_fault)?),
            _ => Value::Number(Number::Fixed(Fixed::new(bits, ty))),
        };
        Ok(self.allocate(value))
    }

    fn select(&self, mut value: Handle, path: &[Selector]) -> FaultResult<Handle> {
        for selector in path {
            value = match selector {
                Selector::Field(name) => match self.value(value) {
                    Some(Value::Object { fields, .. }) => fields
                        .iter()
                        .find(|(key, _)| key.as_ref() == name)
                        .map(|(_, value)| *value)
                        .ok_or_else(address_fault)?,
                    _ => return Err(address_fault()),
                },
                Selector::Index(index) => *self
                    .array(value)?
                    .0
                    .get(*index)
                    .ok_or_else(|| Fault::new("IndexError", "array index is out of range"))?,
            };
        }
        Ok(value)
    }

    fn replace(&mut self, root: Handle, path: &[Selector], value: Handle) -> FaultResult<Handle> {
        let Some((selector, rest)) = path.split_first() else {
            return Ok(value);
        };
        let old = self.select(root, std::slice::from_ref(selector))?;
        let value = self.replace(old, rest, value)?;
        match selector {
            Selector::Field(name) => self.execute::<FIELD_SET, false>(root, value, 0, name),
            Selector::Index(index) => self.store_element(root, *index, value),
        }
    }

    pub(super) fn get_addressed(&mut self, frame: usize, slot: usize) -> Handle {
        let root = self.roots[frame][slot];
        let key = (frame, slot);
        let Some(regions) = self.regions.remove(&key) else {
            return root;
        };
        let mut value = root;
        for region in &regions {
            value = region.snapshot(self, value).unwrap_or_else(|fault| {
                // Invalid typed data written through a reinterpreted pointer.
                self.pending = Some(fault);
                value
            });
        }
        self.regions.insert(key, regions);
        value
    }

    pub(super) fn set_addressed(&mut self, frame: usize, slot: usize, value: Handle) {
        self.roots[frame][slot] = value;
        let key = (frame, slot);
        if let Some(mut regions) = self.regions.remove(&key) {
            regions.retain_mut(|region| {
                (value != 0 || region.place.ty == NATIVE_POINTER && region.place.path.is_empty())
                    && region.update(self, value).is_ok()
            });
            if !regions.is_empty() {
                self.regions.insert(key, regions);
            }
        }
    }

    pub(super) fn drop_addressed(&mut self, frame: usize) {
        self.regions.retain(|&(owner, _), _| owner < frame);
    }

    fn take_address(
        &mut self,
        frame: usize,
        slot: usize,
        indices: Handle,
        text: &str,
    ) -> FaultResult<Handle> {
        let mut parts = text.split('.');
        let ty = parts.next().unwrap().parse().expect("compiler native type");
        let mut indices = if indices == 0 {
            &[][..]
        } else {
            self.array(indices)?.0.as_slice()
        }
        .iter();
        let mut path = parts
            .map(|part| {
                if part == "#" {
                    Ok(Selector::Index(self.index(*indices.next().unwrap())?))
                } else {
                    Ok(Selector::Field(part.into()))
                }
            })
            .collect::<FaultResult<Vec<_>>>()?;
        let index = match path.last() {
            Some(Selector::Index(index)) => {
                let index = *index;
                path.pop();
                Some(index)
            }
            _ => None,
        };
        let place = Place {
            path,
            array: index.is_some(),
            ty,
        };
        let key = (frame, slot);
        let mut regions = self.regions.remove(&key).unwrap_or_default();
        let result = (|| {
            let region = match regions.iter().position(|region| region.place == place) {
                Some(i) => &mut regions[i],
                None => {
                    let mut region = Region::new(place);
                    region.update(self, self.roots[frame][slot])?;
                    regions.push(region);
                    regions.last_mut().unwrap()
                }
            };
            let index = index.unwrap_or(0);
            if index >= region.len {
                return Err(Fault::new("IndexError", "array index is out of range"));
            }
            Ok(region.address(index))
        })();
        if !regions.is_empty() {
            self.regions.insert(key, regions);
        }
        Ok(self.box_pointer(result?))
    }

    pub(super) fn pointer_operation<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
        text: &str,
    ) -> FaultResult<Handle> {
        match OP {
            ADDRESS => self.take_address(a as usize, b as usize, c, text),
            PTR_LOAD | PTR_STORE => {
                let address = self.pointer(a)?;
                let size = width(b as u32);
                if address == 0 || !address.is_multiple_of(size) {
                    return Err(address_fault());
                }
                // Axtra unsafe code must guarantee a live allocation, bounds and valid data.
                if OP == PTR_LOAD {
                    self.box_bits(unsafe { read_bits(address, size) }, b as u32)
                } else {
                    let bits = self.native_bits(c, b as u32)?;
                    unsafe { write_bits(address, size, bits) };
                    Ok(0)
                }
            }
            PTR_COMPARE => {
                let equal = self.pointer(a)? == self.pointer(b)?;
                Ok(self.allocate(Value::Bool(equal != (c != 0))))
            }
            PTR_CAST => {
                if b as u32 == NATIVE_POINTER {
                    let bits = self.fixed(a)?.bits;
                    Ok(self.box_pointer(bits as usize))
                } else {
                    let address = self.pointer(a)?;
                    self.box_bits(address as u128, b as u32)
                }
            }
            PTR_OFFSET => {
                let offset = if let Ok(fixed) = self.fixed(b) {
                    if fixed.signed() {
                        fixed.bits as i128
                    } else {
                        i128::try_from(fixed.bits).map_err(|_| offset_fault())?
                    }
                } else {
                    i128::try_from(self.exact_integer(b)?).map_err(|_| offset_fault())?
                };
                let scale = width(c as u32) as i128 * if text == "-" { -1 } else { 1 };
                let distance = offset
                    .checked_mul(scale)
                    .and_then(|n| isize::try_from(n).ok())
                    .ok_or_else(offset_fault)?;
                let base = self.pointer(a)?;
                if base == 0 {
                    return Err(address_fault());
                }
                let address = base.checked_add_signed(distance).ok_or_else(offset_fault)?;
                Ok(self.box_pointer(address))
            }
            PTR_DISTANCE => {
                let left = self.pointer(a)?;
                let right = self.pointer(b)?;
                if left == 0 || right == 0 {
                    return Err(address_fault());
                }
                let bytes = left as i128 - right as i128;
                let size = width(c as u32) as i128;
                let distance = isize::try_from(bytes / size).map_err(|_| offset_fault())?;
                if bytes % size != 0 {
                    return Err(offset_fault());
                }
                let ty = if usize::BITS == 64 { I64 } else { I32 };
                self.box_bits(distance as u128, ty)
            }
            _ => unreachable!(),
        }
    }
}
