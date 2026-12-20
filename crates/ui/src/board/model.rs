use irontomb_core::operations::Id;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewKind {
    List,
    Kanban,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Column {
    pub id: Id,
    pub label: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Card {
    pub id: Id,
    pub title: String,
    pub description: String,
    pub state: Id,
    pub rank: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoardView {
    pub columns: Vec<Column>,
    pub cards: Vec<Card>,
}

impl BoardView {
    pub fn ordered_ids(&self) -> Vec<u64> {
        self.cards.iter().map(|card| card.id.get()).collect()
    }

    pub fn card(&self, id: Id) -> Option<&Card> {
        self.cards.iter().find(|card| card.id == id)
    }
}

/// Both layouts group the same cards. Order is rank, then ascending id.
pub fn project(view: &BoardView, kind: ViewKind) -> Vec<(Column, Vec<Card>)> {
    let _ = kind;
    view.columns
        .iter()
        .map(|column| {
            let cards = view
                .cards
                .iter()
                .filter(|card| card.state == column.id)
                .cloned()
                .collect();
            (column.clone(), cards)
        })
        .collect()
}

pub fn sort_cards(cards: &mut [Card]) {
    cards.sort_by_key(|card| (card.rank, card.id));
}
