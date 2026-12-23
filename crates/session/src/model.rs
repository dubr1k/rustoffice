/// Модель редактора, которой управляет сеанс.
pub trait Model: Clone {
    type Operation: Clone + std::fmt::Debug;
    type Selection: Clone + PartialEq + Default + std::fmt::Debug;
    type Error: std::error::Error;

    /// Применяет операцию и возвращает операцию, восстанавливающую прежнее состояние.
    ///
    /// При ошибке модель обязана остаться неизменённой.
    fn apply(&mut self, operation: &Self::Operation) -> Result<Self::Operation, Self::Error>;

    /// Дополняет группу операций связанными правками до её применения.
    fn complete(
        &self,
        operations: Vec<Self::Operation>,
    ) -> Result<Vec<Self::Operation>, Self::Error> {
        Ok(operations)
    }

    /// Дополняет операцию перед записью в историю: модель может показывать
    /// часть документа, и отмена должна найти то же место.
    fn seal(&self, operation: Self::Operation) -> Self::Operation {
        operation
    }

    /// Вызывается после завершения группы операций, отмены или повтора.
    /// Здесь таблица пересчитывает зависимые ячейки один раз на транзакцию.
    fn settle(&mut self) {}
}
