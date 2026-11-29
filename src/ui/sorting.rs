use crate::scan::Node;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    Size,
    Files,
    Share,
}

impl Column {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Имя",
            Self::Size => "Размер",
            Self::Files => "Файлов",
            Self::Share => "Доля в папке",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Sort {
    pub column: Column,
    pub ascending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            column: Column::Size,
            ascending: false,
        }
    }
}

impl Sort {
    pub fn choose(&mut self, column: Column) {
        self.ascending = if self.column == column {
            !self.ascending
        } else {
            column == Column::Name
        };
        self.column = column;
    }

    pub fn children(self, node: &Node) -> Vec<&Node> {
        let mut children: Vec<_> = node.children.iter().collect();
        if self.column == Column::Name {
            children.sort_by_cached_key(|node| node.name.to_string_lossy().to_lowercase());
            if !self.ascending {
                children.reverse();
            }
        } else {
            children.sort_unstable_by(|a, b| {
                let order = if self.column == Column::Files {
                    a.files.cmp(&b.files)
                } else {
                    a.size.cmp(&b.size)
                };
                let order = if self.ascending {
                    order
                } else {
                    order.reverse()
                };
                order.then_with(|| a.name.cmp(&b.name))
            });
        }
        children
    }
}
