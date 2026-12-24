//! Finds the bundle (config, styles, shield) and the engine, in an unzipped release or a cloned repo.

use std::env;
use std::path::{Path, PathBuf, absolute};

use anyhow::{Context, Result, bail};

const CONFIG: &str = r"config\hala.config.json";
const ENGINE: &str = r"engine\HalaEngine.exe";

#[derive(Debug, Clone)]
pub struct Layout {
    /// Folder with `config`, `styles`, `shield` and so on.
    pub bundle: PathBuf,
    /// The repo root, or the bundle itself in an unzipped release.
    pub base: PathBuf,
    /// True in an unzipped release.
    pub standalone: bool,
}

pub fn exe_dir() -> Result<PathBuf> {
    let exe = env::current_exe().context("Could not find this program's folder")?;
    Ok(exe.parent().unwrap_or(&exe).to_path_buf())
}

impl Layout {
    pub fn find() -> Result<Self> {
        let exe = exe_dir()?;
        if exe.join(CONFIG).is_file() {
            return Ok(Self { bundle: exe.clone(), base: exe, standalone: true });
        }
        let current = env::current_dir().unwrap_or_default();
        match exe.ancestors().chain(current.ancestors()).find(|dir| dir.join("alpha-bundle").join(CONFIG).is_file()) {
            Some(repo) => Ok(Self::repo(repo)),
            None => bail!("config\\hala.config.json was not found next to this program or in a cloned repo."),
        }
    }

    pub fn repo(root: &Path) -> Self {
        Self { bundle: root.join("alpha-bundle"), base: root.to_path_buf(), standalone: false }
    }

    pub fn engine(&self, explicit: Option<&str>) -> Result<PathBuf> {
        let candidates = match explicit {
            Some(path) => vec![absolute(path).with_context(|| format!("Not a valid path: {path}"))?],
            None => vec![
                self.bundle.join(ENGINE),
                self.base.join(r"dist\HalaBrowser").join(ENGINE),
                self.base.join(r"HalaBrowser\dist\HalaBrowser").join(ENGINE),
            ],
        };
        candidates
            .into_iter()
            .find(|path| path.is_file())
            .context("HalaEngine.exe not found. Put the engine in the \"engine\" folder or pass --engine-path.")
    }
}
