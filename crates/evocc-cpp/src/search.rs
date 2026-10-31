//! The search for the file of `-include`.
use super::*;

impl Preprocessor {
    /// GCC reads `-include FILE` as `#include "FILE"` at the top of the source,
    /// with the working directory searched first and then the directories of
    /// `#include "..."`. No includer lies beside a forced file.
    pub(super) fn forced_include_path(&self, requested: &str) -> Option<String> {
        resolved_existing_path(std::path::Path::new(requested)).or_else(|| {
            resolve_include_with_origin(
                requested,
                IncludeKind::Angle,
                &self.current_file,
                &[],
                &self.include_paths,
                self.standard_includes,
                None,
            )
            .map(|(resolved, _)| resolved)
        })
    }
}
