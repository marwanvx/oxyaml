use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;

use oxyaml_schema::{LoadError, SchemaId, SchemaLoader, resolve_schema};
use url::Url;

struct FileLoader;

impl SchemaLoader for FileLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        let path = Url::parse(id.as_str())
            .ok()
            .and_then(|url| url.to_file_path().ok())
            .ok_or_else(|| LoadError::new("expected a file URL"))?;
        std::fs::read_to_string(path).map_err(|err| LoadError::new(err.to_string()))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("usage: compile_schema FILE")?,
    );
    let url = Url::from_file_path(path.canonicalize()?).map_err(|()| "invalid schema path")?;
    let id = SchemaId::new(url.as_str());
    let start = Instant::now();
    let resolved = resolve_schema(&FileLoader, &id)?;
    let elapsed = start.elapsed();
    if !resolved.errors.is_empty() {
        return Err(format!("schema resolution errors: {:?}", resolved.errors).into());
    }
    println!("{:.3} ms", elapsed.as_secs_f64() * 1000.0);
    Ok(())
}
