use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

static FILES: Registry<Mutex<File>> = Registry::new();

fn text_path(path: &Path) -> FaultResult<&str> {
    path.to_str()
        .ok_or_else(|| value_error("path is not valid UTF-8"))
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::RootDir) => {}
                _ => normalized.push(component),
            },
            _ => normalized.push(component),
        }
    }
    if normalized.as_os_str().is_empty() {
        normalized.push(".");
    }
    normalized
}

impl State {
    #[inline(always)]
    pub(super) fn std_file<const OP: u32>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        let error = os_error("IoError");
        if matches!(OP, FREAD..=FCLOSE) {
            let id = self.std_uint(a)?;
            if OP == FCLOSE {
                FILES.remove(id)?;
                return Ok(0);
            }
            let file = FILES.get(id)?;
            let mut file = mutex(&file);
            return match OP {
                FREAD => {
                    let bytes = limited_read(&mut *file, self.std_uint(b)?).map_err(error)?;
                    Ok(self.std_box_bytes(&bytes))
                }
                FREAD_ALL => {
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes).map_err(error)?;
                    Ok(self.std_box_bytes(&bytes))
                }
                FWRITE => {
                    Ok(self.std_box_uint(file.write(&self.std_bytes(b)?).map_err(error)? as u64))
                }
                FWRITE_ALL => {
                    file.write_all(&self.std_bytes(b)?).map_err(error)?;
                    Ok(0)
                }
                FSEEK => Ok(self.std_box_uint(
                    file.seek(SeekFrom::Start(self.std_uint(b)?))
                        .map_err(error)?,
                )),
                FTELL => Ok(self.std_box_uint(file.stream_position().map_err(error)?)),
                FFLUSH => {
                    file.flush().map_err(error)?;
                    Ok(0)
                }
                _ => unreachable!(),
            };
        }

        let path = self.word(a)?;
        let path = Path::new(path.as_ref());
        match OP {
            FOPEN | FCREATE => {
                let mut options = OpenOptions::new();
                let mode = match (OP, b) {
                    (FCREATE, _) => std::borrow::Cow::Borrowed("w+"),
                    (FOPEN, 0) => std::borrow::Cow::Borrowed("r"),
                    _ => self.word(b)?,
                };
                match mode.as_ref() {
                    "r" => {
                        options.read(true);
                    }
                    "r+" => {
                        options.read(true).write(true);
                    }
                    "w" | "w+" => {
                        options
                            .read(mode == "w+")
                            .write(true)
                            .create(true)
                            .truncate(true);
                    }
                    "a" | "a+" => {
                        options.read(mode == "a+").append(true).create(true);
                    }
                    "x" | "x+" => {
                        options.read(mode == "x+").write(true).create_new(true);
                    }
                    _ => {
                        return Err(value_error(
                            "file mode must be r, r+, w, w+, a, a+, x or x+",
                        ));
                    }
                }
                let file = options.open(path).map_err(error)?;
                Ok(self.std_box_uint(FILES.insert(Mutex::new(file))))
            }
            IS_FILE => Ok(self.allocate(Value::Bool(path.is_file()))),
            IS_DIR => Ok(self.allocate(Value::Bool(path.is_dir()))),
            CREATE_DIR | CREATE_DIRS | REMOVE_FILE | REMOVE_DIR | RENAME => {
                match OP {
                    CREATE_DIR => fs::create_dir(path),
                    CREATE_DIRS => fs::create_dir_all(path),
                    REMOVE_FILE => fs::remove_file(path),
                    REMOVE_DIR => fs::remove_dir(path),
                    RENAME => fs::rename(path, self.word(b)?.as_ref()),
                    _ => unreachable!(),
                }
                .map_err(error)?;
                Ok(0)
            }
            FILE_COPY => {
                let length = fs::copy(path, self.word(b)?.as_ref()).map_err(error)?;
                Ok(self.std_box_uint(length))
            }
            METADATA => {
                let m = fs::metadata(path).map_err(error)?;
                let size = self.std_box_uint(m.len());
                let is_file = self.allocate(Value::Bool(m.is_file()));
                let is_dir = self.allocate(Value::Bool(m.is_dir()));
                let readonly = self.allocate(Value::Bool(m.permissions().readonly()));
                Ok(self.std_record(&[
                    ("size", size),
                    ("is_file", is_file),
                    ("is_dir", is_dir),
                    ("readonly", readonly),
                ]))
            }
            READ_DIR => {
                let paths = fs::read_dir(path)
                    .map_err(os_error("IoError"))?
                    .map(|entry| {
                        let path = entry.map_err(os_error("IoError"))?.path();
                        text_path(&path).map(str::to_owned)
                    })
                    .collect::<FaultResult<Vec<_>>>()?;
                Ok(self.std_box_strings(paths))
            }
            PATH_JOIN | ABSOLUTE | NORMALIZE => {
                let path = match OP {
                    PATH_JOIN => path.join(self.word(b)?.as_ref()),
                    ABSOLUTE => std::path::absolute(path).map_err(error)?,
                    NORMALIZE => normalize(path),
                    _ => unreachable!(),
                };
                Ok(self.std_box_text(text_path(&path)?))
            }
            PARENT | FILENAME | EXTENSION => {
                let value = match OP {
                    PARENT => path.parent().map(Path::as_os_str),
                    FILENAME => path.file_name(),
                    EXTENSION => path.extension(),
                    _ => unreachable!(),
                };
                match value {
                    Some(value) => {
                        let value = value
                            .to_str()
                            .ok_or_else(|| value_error("path is not valid UTF-8"))?;
                        let value: Rc<str> = value.into();
                        Ok(self.std_box_text(value))
                    }
                    None => Ok(0),
                }
            }
            _ => unreachable!(),
        }
    }
}
