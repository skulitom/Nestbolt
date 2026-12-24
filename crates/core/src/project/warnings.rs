//! What the import said, with the file that each message is about: for the
//! report of a nest, which can be all that anyone reads the next morning.
use super::*;
use crate::import::OptionNames;

/// Something the import said about a drawing or a parts list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ImportWarning {
    /// The drawing or the parts list it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub message: String,
}

impl Library {
    /// The import's messages in their order, file by file, with the options that
    /// settle them as the calling program calls them.
    pub fn import_warnings(&self, options: &OptionNames) -> Vec<ImportWarning> {
        let drawings = self.imports.iter().map(|i| i.file.as_str());
        let sources = self.parts.iter().map(|p| self.file_of(p));
        let files: std::collections::BTreeSet<_> = drawings.chain(sources).collect();
        let project = self.lightburn.as_ref().map(|p| p.file.as_str());
        let split = |warning: &str| {
            let about = |file: &str| Some(warning.strip_prefix(file)?.strip_prefix(": ")?.len());
            // The longest, for the file `a: b.svg` beside `a`.
            let known = files.iter().filter(|f| about(f).is_some());
            let known = known.max_by_key(|f| f.len()).copied();
            // A list that only orders drawn parts has left no other trace.
            let list = || warning.split_once(": ").map(|(f, _)| f);
            let file = known.or_else(|| list().filter(|f| is_list(f)));
            let message = file.map_or(warning, |f| &warning[f.len() + 2..]);
            ImportWarning {
                file: file.or(project).map(str::to_owned),
                message: message.to_owned(),
            }
        };
        (self.warnings.iter())
            .map(|w| split(&crate::import::with_option_names(w, options)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_import_message_is_listed_with_its_file() {
        let square = |id: &str| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg"><rect id="{id}" width="90" height="60"/></svg>"#
            )
        };
        let files = [
            ("plate.svg".to_owned(), square("a")),
            ("plate.svg: old.svg".to_owned(), square("b")),
        ];
        let mut library = Library::import(&files, &Default::default()).unwrap();
        let rows = "name,quantity\nplate,2\nnothing,1\n".to_owned().into();
        let list = ListOptions::default();
        library.set_list("order.csv", &rows, &list, true).unwrap();
        library.warnings.push("a note of another program".into());
        let said = library.import_warnings(&OptionNames {
            svg_unit: "--svg-unit",
            dxf_unit: "--dxf-unit",
            layers: "--layers",
            solid: "--solid",
        });
        assert_eq!(said.len(), library.warnings.len());
        let about = |file| said.iter().filter(move |w| w.file.as_deref() == file);
        for file in ["plate.svg", "plate.svg: old.svg"] {
            let scale: Vec<_> = about(Some(file)).collect();
            assert_eq!(scale.len(), 1, "{said:?}");
            let message = &scale[0].message;
            assert!(
                message.contains("import again with --svg-unit"),
                "{message}"
            );
            assert!(!message.contains(file), "{message}");
        }
        let left_out = about(Some("order.csv")).any(|w| w.message.starts_with("LEFT OUT line 3"));
        assert!(left_out, "{said:?}");
        let other: Vec<_> = about(None).collect();
        assert_eq!(other[0].message, "a note of another program");
    }
}
