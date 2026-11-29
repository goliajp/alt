//! A working-tree file as the index would store it.

use super::*;

impl NativeRepo<'_> {
    /// Working-tree `content` of `path` as it is stored, when that differs.
    /// `index` is where an `auto` path's staged content is looked up. A
    /// failure is left with the converter: see [`Converter::check`].
    pub(in crate::native) fn stored_form(
        &self,
        converter: &Converter,
        index: &Index,
        path: &[u8],
        content: &[u8],
    ) -> Option<Vec<u8>> {
        // the index is ordered by path, then stage
        let from = index.entries.partition_point(|e| e.path.as_slice() < path);
        let staged = index.entries[from..]
            .iter()
            .take_while(|e| e.path.as_slice() == path)
            .find(|e| e.stage() == 0);
        self.stored_form_of(converter, staged.map(|e| e.oid), path, content)
    }

    /// [`stored_form`](Self::stored_form) for a path whose staged blob,
    /// if it has one, is `staged`. A staged blob the store does not hold
    /// counts as one without CRLF, as it does for git: the path is then
    /// stored as a new file is, which is how it can be added again.
    pub(in crate::native) fn stored_form_of(
        &self,
        converter: &Converter,
        staged: Option<ObjectId>,
        path: &[u8],
        content: &[u8],
    ) -> Option<Vec<u8>> {
        converter.to_store(
            path,
            content,
            &|| match staged.map(|oid| self.store.odb.get(&oid)) {
                Some(Ok(Some(blob))) => attributes::stored_with_crlf(&blob.data),
                Some(Err(e)) => {
                    converter.fail(e.into());
                    false
                }
                Some(Ok(None)) | None => false,
            },
        )
    }
}

impl NativeRepo<'_> {
    /// A converter that reads `.gitattributes` from the working tree as
    /// it is once the attribute files `coming` are in it.
    pub(in crate::native) fn converter_beside(
        &self,
        coming: &[tree_state::Attributes],
    ) -> Res<Converter> {
        let layer = |(dir, content): &tree_state::Attributes| {
            let layer = content.as_ref().map(|c| Rc::new(Layer::parse(c, dir)));
            (dir.clone(), layer.filter(|l| !l.is_empty()))
        };
        let known = coming.iter().map(layer).collect();
        self.converter_over(Tree::Disk(RefCell::new(known)))
    }
}

impl Converter {
    /// Whether `written`, the content of a file at `path`, is stored as
    /// `blob`, the blob staged there. A path a filter command cleans is
    /// taken for one that is not.
    pub(in crate::native) fn restores(&self, path: &[u8], written: &[u8], blob: &[u8]) -> bool {
        if self.driver(&self.attributes(path)).is_some() {
            return false;
        }
        let stored = self.to_store(path, written, &|| attributes::stored_with_crlf(blob));
        stored.as_deref().unwrap_or(written) == blob
    }
}
