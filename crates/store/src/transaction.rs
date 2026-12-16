use irontomb_core::Board;

// The transaction owns the writer guard. Dropping it without commit aborts.
pub(crate) trait Writer {
    fn read(&self) -> Result<Board, String>;
    fn commit(self, board: Board) -> Result<(), String>;
}

pub(crate) trait Backend {
    type Guard<'a>: Writer
    where
        Self: 'a;

    fn begin_immediate(&mut self) -> Result<Self::Guard<'_>, String>;
}

pub(crate) fn update<T>(
    backend: &mut impl Backend,
    change: impl FnOnce(&mut Board) -> Result<T, String>,
) -> Result<T, String> {
    let tx = backend.begin_immediate()?;
    let mut board = tx.read()?;
    let result = change(&mut board)?;
    tx.commit(board)?;
    Ok(result)
}

pub(crate) fn replace(current: &mut Board, expected: &Board, next: Board) -> Result<(), String> {
    if current != expected {
        return Err("Board changed elsewhere. Reload before saving.".into());
    }
    *current = next;
    Ok(())
}
