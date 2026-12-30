#[cfg(test)]
mod tests {
    use ficflow::interfaces::gui::{AppConfig, ColumnKey, ColumnSetup, SortPref};

    fn setup_with(columns: &[ColumnKey]) -> ColumnSetup {
        ColumnSetup {
            columns: columns.to_vec(),
            sort: SortPref::default(),
        }
    }

    #[test]
    fn reorder_moves_column_right_after_target() {
        let mut setup = setup_with(&[ColumnKey::Title, ColumnKey::Author, ColumnKey::Status]);

        setup.move_column(ColumnKey::Title, ColumnKey::Status, true);

        assert_eq!(
            setup.columns,
            vec![ColumnKey::Author, ColumnKey::Status, ColumnKey::Title]
        );
    }

    #[test]
    fn reorder_moves_column_left_before_target() {
        let mut setup = setup_with(&[ColumnKey::Title, ColumnKey::Author, ColumnKey::Status]);

        setup.move_column(ColumnKey::Status, ColumnKey::Title, false);

        assert_eq!(
            setup.columns,
            vec![ColumnKey::Status, ColumnKey::Title, ColumnKey::Author]
        );
    }

    #[test]
    fn reorder_inserts_before_right_neighbour() {
        let mut setup = setup_with(&[ColumnKey::Title, ColumnKey::Author, ColumnKey::Status]);

        setup.move_column(ColumnKey::Title, ColumnKey::Status, false);

        assert_eq!(
            setup.columns,
            vec![ColumnKey::Author, ColumnKey::Title, ColumnKey::Status]
        );
    }

    #[test]
    fn reorder_onto_itself_is_a_noop() {
        let mut setup = setup_with(&[ColumnKey::Title, ColumnKey::Author]);

        setup.move_column(ColumnKey::Title, ColumnKey::Title, true);

        assert_eq!(setup.columns, vec![ColumnKey::Title, ColumnKey::Author]);
    }

    #[test]
    fn reorder_with_hidden_column_is_a_noop() {
        let mut setup = setup_with(&[ColumnKey::Title, ColumnKey::Author]);

        setup.move_column(ColumnKey::Words, ColumnKey::Title, true);
        setup.move_column(ColumnKey::Title, ColumnKey::Words, true);

        assert_eq!(setup.columns, vec![ColumnKey::Title, ColumnKey::Author]);
    }

    #[test]
    fn custom_column_order_survives_config_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.set_shared_columns(setup_with(&[
            ColumnKey::Updated,
            ColumnKey::Rating,
            ColumnKey::Title,
            ColumnKey::Author,
        ]));

        let text = toml::to_string_pretty(&cfg).unwrap();
        let reloaded: AppConfig = toml::from_str(&text).unwrap();

        assert_eq!(reloaded.shared_columns(), cfg.shared_columns());
    }
}
