use super::*;

fn model(sql: &str) -> Model {
    parse(sql).unwrap()
}

fn names(m: &Model) -> Vec<&str> {
    m.entities.iter().map(|e| e.name.as_str()).collect()
}

fn columns(m: &Model, entity: usize) -> Vec<(&str, &str, &str)> {
    m.entities[entity].attrs.iter().map(|a| (a.ty.as_str(), a.name.as_str(), a.marks.as_str())).collect()
}

fn ends(m: &Model) -> Vec<(&str, Card, Card, &str, &str)> {
    m.rels.iter().map(|r| (m.entities[r.a].name.as_str(), r.ca, r.cb, m.entities[r.b].name.as_str(), r.label.as_str())).collect()
}

#[test]
fn sql_and_the_equivalent_mermaid_text_give_the_same_model() {
    let sql = r#"
        CREATE TABLE customer (id int PRIMARY KEY, email varchar(255) NOT NULL UNIQUE);
        CREATE TABLE profile (customer_id int PRIMARY KEY REFERENCES customer (id), bio text);
        CREATE TABLE orders (
            id int PRIMARY KEY,
            customer_id int NOT NULL REFERENCES customer (id),
            referrer_id int REFERENCES customer (id)
        );
        CREATE TABLE line (
            order_id int, line_no int, PRIMARY KEY (order_id, line_no),
            FOREIGN KEY (order_id) REFERENCES orders (id)
        );
    "#;
    let mermaid = r#"erDiagram
        customer {
            int id PK
            varchar(255) email UK
        }
        profile {
            int customer_id PK, FK
            text bio
        }
        orders {
            int id PK
            int customer_id FK
            int referrer_id FK
        }
        line {
            int order_id PK, FK
            int line_no PK
        }
        customer ||--o| profile : customer_id
        customer ||--o{ orders : customer_id
        customer |o--o{ orders : referrer_id
        orders ||--o{ line : order_id
    "#;
    let (a, b) = (model(sql), crate::parse::parse(mermaid).unwrap());
    assert_eq!(format!("{:?}", a.entities), format!("{:?}", b.entities));
    assert_eq!(format!("{:?}", a.rels), format!("{:?}", b.rels));
}

#[test]
fn comments_and_every_quoting_style() {
    let m = model(
        "-- a; (comment\n/* CREATE TABLE no (x int); /* nested */ still */\nCREATE TABLE \"Order Items\" ([Item Id] INT, `group` TEXT DEFAULT 'a;b)--c', \"say \"\"hi\"\"\" int);\n# trailing\nCREATE TABLE 'legacy' (a, b);",
    );
    assert_eq!(names(&m), ["Order Items", "legacy"]);
    assert_eq!(columns(&m, 0), [("INT", "Item Id", ""), ("TEXT", "group", ""), ("int", "say \"hi\"", "")]);
    assert_eq!(columns(&m, 1), [("", "a", ""), ("", "b", "")]);
}

#[test]
fn types_keep_their_arguments_and_lose_the_default_schema() {
    let m = model("CREATE TABLE t (a character varying(255) NOT NULL, b numeric(10, 2), c timestamp(3) without time zone, d text[], e int[3], f public.mood, g double precision, h int unsigned AUTO_INCREMENT, i TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_bin);");
    let types: Vec<_> = m.entities[0].attrs.iter().map(|a| a.ty.as_str()).collect();
    assert_eq!(types, ["character varying(255)", "numeric(10,2)", "timestamp(3) without time zone", "text[]", "int[3]", "mood", "double precision", "int unsigned", "TEXT"]);
}

#[test]
fn columns_named_like_index_keywords_are_columns() {
    let m = model("CREATE TABLE t (key varchar(10), index int, period timestamp DEFAULT now(), KEY idx_a (key), INDEX (index), FULLTEXT KEY ft USING BTREE (key), EXCLUDE USING gist (period WITH &&), CHECK (index > 0));");
    assert_eq!(columns(&m, 0).iter().map(|c| c.1).collect::<Vec<_>>(), ["key", "index", "period"]);
}

#[test]
fn composite_keys_and_unique_sets_decide_one_to_one() {
    let m = model(
        "CREATE TABLE p (a int, b int, PRIMARY KEY (a, b));
         CREATE TABLE one (x int NOT NULL, y int NOT NULL, UNIQUE (x, y), FOREIGN KEY (x, y) REFERENCES p (a, b) ON DELETE SET NULL);
         CREATE TABLE many (x int, y int, z int, UNIQUE (x, z), FOREIGN KEY (x, y) REFERENCES p);",
    );
    assert_eq!(ends(&m), [("p", Card::One, Card::ZeroOne, "one", "x, y"), ("p", Card::ZeroOne, Card::ZeroMany, "many", "x, y")]);
    assert_eq!(columns(&m, 0), [("int", "a", "PK"), ("int", "b", "PK")]);
    assert_eq!(columns(&m, 1), [("int", "x", "FK"), ("int", "y", "FK")]);
}

#[test]
fn unique_indexes_count_as_unique_constraints() {
    let m = model(
        "CREATE TABLE public.p (id int PRIMARY KEY);
         CREATE TABLE \"One\" (\"pId\" int NOT NULL REFERENCES p);
         CREATE TABLE two (a int REFERENCES p, b int, email text);
         CREATE TABLE `my` (`p_id` int NOT NULL, FOREIGN KEY (`p_id`) REFERENCES `p` (`id`));
         CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS \"One_pId_key\" ON public.\"One\" USING btree (\"pId\" DESC NULLS LAST);
         CREATE UNIQUE INDEX two_ab ON ONLY public.two (a, b) INCLUDE (email);
         CREATE UNIQUE INDEX `my_key` USING BTREE ON `my` (`p_id`(10));",
    );
    assert_eq!(m.rels.iter().map(|r| r.cb).collect::<Vec<_>>(), [Card::ZeroOne, Card::ZeroMany, Card::ZeroOne]);
    assert_eq!(columns(&m, 1), [("int", "pId", "FK, UK")]);
    assert_eq!(columns(&m, 2)[0], ("int", "a", "FK"));
}

#[test]
fn a_composite_unique_index_makes_a_composite_key_one_to_one() {
    let m = model("CREATE TABLE p (a int, b int, PRIMARY KEY (a, b)); CREATE TABLE c (x int, y int, FOREIGN KEY (x, y) REFERENCES p); CREATE UNIQUE INDEX ON c (x, y);");
    assert_eq!(ends(&m), [("p", Card::ZeroOne, Card::ZeroOne, "c", "x, y")]);
}

#[test]
fn partial_expression_and_plain_indexes_are_not_unique_constraints() {
    let m = model(
        "CREATE TABLE p (id int PRIMARY KEY);
         CREATE TABLE c (p_id int REFERENCES p, deleted boolean, name text);
         CREATE UNIQUE INDEX a ON c (p_id) WHERE (deleted = false);
         CREATE UNIQUE INDEX b ON c (lower(name), p_id);
         CREATE UNIQUE INDEX d ON c ((p_id + 1));
         CREATE INDEX e ON c (p_id);",
    );
    assert_eq!(m.rels[0].cb, Card::ZeroMany);
}

#[test]
fn alter_table_adds_keys_and_columns() {
    let m = model(
        "CREATE TABLE ONE_ (id int NOT NULL);
         CREATE TABLE two (one_id int);
         ALTER TABLE ONLY public.one_ ADD CONSTRAINT one_pkey PRIMARY KEY (id);
         ALTER TABLE IF EXISTS two ADD COLUMN id int NOT NULL, ADD CONSTRAINT u UNIQUE KEY u (one_id), ADD CONSTRAINT fk FOREIGN KEY (one_id) REFERENCES One_ (id) NOT VALID, ADD KEY k (id), ADD CONSTRAINT c CHECK (id > 0);",
    );
    assert_eq!(columns(&m, 1), [("int", "one_id", "FK, UK"), ("int", "id", "")]);
    assert_eq!(ends(&m), [("ONE_", Card::ZeroOne, Card::ZeroOne, "two", "one_id")]);
}

#[test]
fn schema_names_show_only_where_two_tables_share_a_name() {
    let m = model(
        "CREATE TABLE public.users (id int PRIMARY KEY);
         CREATE TABLE auth.users (id int PRIMARY KEY);
         CREATE TABLE auth.sessions (user_id int REFERENCES users (id), owner int REFERENCES public.users (id), who int REFERENCES billing.accounts);",
    );
    assert_eq!(names(&m), ["users", "auth.users", "sessions", "billing.accounts"]);
    assert_eq!(m.rels.iter().map(|r| r.a).collect::<Vec<_>>(), [1, 0, 3]);
    assert!(m.notes[0].contains("billing.accounts"), "{:?}", m.notes);
}

#[test]
fn enum_values_and_column_comments_fill_the_comment_column() {
    let m = model(
        "CREATE TYPE public.mood AS ENUM ('sad', 'ok', 'happy');
         CREATE TABLE t (a public.mood, b enum('x','y') NOT NULL, c int COMMENT 'the c', d mood, e set('aaaaaaaaaaaaaaa','bbbbbbbbbbbbbbbbbbbbbbbbb','c'));
         COMMENT ON COLUMN public.t.d IS 'how\nit''s going';",
    );
    let got: Vec<_> = m.entities[0].attrs.iter().map(|a| (a.ty.as_str(), a.comment.as_str())).collect();
    assert_eq!(got, [("mood", "sad, ok, happy"), ("enum", "x, y"), ("int", "the c"), ("mood", "how it's going"), ("set", "aaaaaaaaaaaaaaa, …")]);
}

#[test]
fn statements_eel_does_not_draw_are_skipped_whole() {
    let m = model(
        "\\restrict abc
         SET standard_conforming_strings = on;
         CREATE FUNCTION f() RETURNS trigger LANGUAGE plpgsql AS $body$ BEGIN CREATE TABLE ghost1 (a int); END; $body$;
         COPY public.t (a) FROM stdin;
it's (unbalanced; CREATE TABLE ghost2 (a int);
\\.
         DELIMITER ;;
         CREATE PROCEDURE p() BEGIN SELECT 1; CREATE TABLE ghost3 (a int); END ;;
         DELIMITER ;
         CREATE INDEX i ON t (a);
         CREATE VIEW v AS SELECT 1;
         INSERT INTO t VALUES ('C:\\');
         GRANT ALL ON t TO someone;
         CREATE TABLE copy AS SELECT * FROM t;
         CREATE TABLE t (a int)",
    );
    assert_eq!(names(&m), ["t"]);
}

#[test]
fn mysql_strings_use_backslash_escapes() {
    let m = model("INSERT INTO `t` VALUES ('it\\'s; (');\nCREATE TABLE `t` (`a` int COMMENT 'it\\'s') ENGINE=InnoDB;");
    assert_eq!(names(&m), ["t"]);
}

#[test]
fn partitions_are_left_out_and_their_keys_move_to_the_parent() {
    let m = model("CREATE TABLE m (at date) PARTITION BY RANGE (at); CREATE TABLE m_1 (at date); ALTER TABLE ONLY m ATTACH PARTITION m_1 FOR VALUES FROM ('a') TO ('b'); CREATE TABLE m_2 PARTITION OF m DEFAULT; CREATE TABLE who (id int PRIMARY KEY); ALTER TABLE ONLY m ADD COLUMN by int NOT NULL; ALTER TABLE m_1 ADD FOREIGN KEY (by) REFERENCES who (id); ALTER TABLE m_2 ADD FOREIGN KEY (by) REFERENCES who (id);");
    assert_eq!(names(&m), ["m", "who"]);
    assert_eq!(ends(&m), [("who", Card::One, Card::ZeroMany, "m", "by")]);
    assert_eq!(columns(&m, 0), [("date", "at", ""), ("int", "by", "FK")]);
}

#[test]
fn errors_name_the_line() {
    assert_eq!(parse("\nCREATE TABLE t (a text DEFAULT 'oops);").unwrap_err(), "line 2: unterminated string");
    assert!(parse("CREATE TABLE t (a int").unwrap_err().contains("line 1: CREATE TABLE t has no closing"));
    assert!(parse("SELECT 1;").unwrap_err().contains("no CREATE TABLE"));
}

#[test]
fn truncated_and_odd_input_does_not_panic() {
    let src = "CREATE TABLE \"é\" (\"ü\" int REFERENCES x(y), k [t] DEFAULT E'\\n', $tag$ z $tag$); ALTER TABLE é ADD FOREIGN KEY (ü) REFERENCES; ALTER TABLE é RENAME ü TO, DROP, ALTER, MODIFY, CHANGE, SET SCHEMA; DROP TABLE; DROP INDEX x ON; ALTER TYPE t ADD VALUE; RENAME TABLE é TO; DO $a$ alter $a$; COMMENT ON COLUMN é.ü IS 'n'; /* x";
    for (i, _) in src.char_indices() {
        let _ = parse(&src[..i]);
        let _ = parse(&src[i..]);
    }
}

#[test]
fn columns_are_added_dropped_renamed_and_retyped() {
    let m = model(
        "CREATE TABLE p (id int PRIMARY KEY);
         CREATE TABLE c (a int, gone int REFERENCES p, b int NOT NULL, note text);
         ALTER TABLE c ADD COLUMN d int REFERENCES p, DROP COLUMN gone, RENAME COLUMN a TO z;
         ALTER TABLE c ALTER COLUMN b DROP NOT NULL, ALTER COLUMN z SET NOT NULL, ALTER COLUMN note SET DATA TYPE varchar(9) USING note::varchar, ALTER COLUMN note SET DEFAULT 'x';
         ALTER TABLE c RENAME b TO y;",
    );
    assert_eq!(columns(&m, 1), [("int", "z", ""), ("int", "y", ""), ("varchar(9)", "note", ""), ("int", "d", "FK")]);
    assert_eq!(ends(&m), [("p", Card::ZeroOne, Card::ZeroMany, "c", "d")]);
}

#[test]
fn mysql_modify_and_change_replace_the_definition_and_keep_the_keys() {
    let m = model(
        "CREATE TABLE `p` (`id` int PRIMARY KEY);
         CREATE TABLE `c` (`p_id` int, `s` enum('a'), FOREIGN KEY (`p_id`) REFERENCES `p` (`id`));
         ALTER TABLE `c` MODIFY COLUMN `p_id` bigint NOT NULL, CHANGE `s` `state` enum('a','b') NOT NULL;",
    );
    assert_eq!(columns(&m, 1), [("bigint", "p_id", "FK"), ("enum", "state", "")]);
    assert_eq!(m.entities[1].attrs[1].comment, "a, b");
    assert_eq!(ends(&m), [("p", Card::One, Card::ZeroMany, "c", "p_id")]);
}

#[test]
fn constraints_are_dropped_by_their_given_or_default_names() {
    let tables = "CREATE TABLE p (id int PRIMARY KEY);
         CREATE TABLE c (a int REFERENCES p, b int CONSTRAINT by_b REFERENCES p, d int UNIQUE, e int, FOREIGN KEY (e) REFERENCES p);
         CREATE UNIQUE INDEX only_a ON c (a);";
    let m = model(&format!("{tables} ALTER TABLE c DROP CONSTRAINT c_a_fkey, DROP CONSTRAINT IF EXISTS by_b, DROP CONSTRAINT c_d_key; DROP INDEX public.only_a; ALTER TABLE p DROP CONSTRAINT p_pkey;"));
    assert_eq!(columns(&m, 1), [("int", "a", ""), ("int", "b", ""), ("int", "d", ""), ("int", "e", "FK")]);
    assert_eq!(columns(&m, 0), [("int", "id", "")]);
    let m = model(&format!("{tables} ALTER TABLE c DROP FOREIGN KEY c_ibfk_2, DROP INDEX d, DROP PRIMARY KEY; DROP INDEX only_a ON c;"));
    assert_eq!(m.rels.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["a", "e"]);
    assert_eq!(columns(&m, 1)[2], ("int", "d", ""));
}

#[test]
fn renaming_a_table_takes_its_references_along() {
    let m = model(
        "CREATE TABLE users (id int PRIMARY KEY);
         CREATE TABLE posts (author int REFERENCES users);
         ALTER TABLE users RENAME TO accounts;
         RENAME TABLE posts TO articles;
         CREATE TABLE users (id int);",
    );
    assert_eq!(names(&m), ["accounts", "articles", "users"]);
    assert_eq!(ends(&m)[0].0, "accounts");
}

#[test]
fn rebuilding_a_table_keeps_what_points_at_it() {
    let m = model(
        "CREATE TABLE u (id int PRIMARY KEY);
         CREATE TABLE p (u_id int REFERENCES u);
         CREATE TABLE new_u (id int PRIMARY KEY, name text);
         DROP TABLE u;
         ALTER TABLE new_u RENAME TO u;",
    );
    assert_eq!(ends(&m), [("u", Card::ZeroOne, Card::ZeroMany, "p", "u_id")]);
    assert_eq!(columns(&m, 1).len(), 2);
}

#[test]
fn dropping_with_cascade_removes_the_references() {
    let m = model("CREATE TABLE a (id int PRIMARY KEY); CREATE TABLE b (a int REFERENCES a); CREATE TABLE s.c (x int); DROP TABLE IF EXISTS a, nothing CASCADE; DROP SCHEMA s CASCADE;");
    assert_eq!(names(&m), ["b"]);
    assert_eq!(columns(&m, 0), [("int", "a", "")]);
    assert!(m.rels.is_empty());
}

#[test]
fn enums_follow_the_values_and_names_a_migration_gives_them() {
    let m = model(
        "CREATE TYPE r AS ENUM ('a', 'c');
         CREATE TABLE t (x r, y r[]);
         ALTER TYPE r ADD VALUE IF NOT EXISTS 'b' BEFORE 'c';
         ALTER TYPE r ADD VALUE 'd';
         ALTER TYPE r RENAME VALUE 'a' TO 'z';
         ALTER TYPE r RENAME TO role;",
    );
    let got: Vec<_> = m.entities[0].attrs.iter().map(|a| (a.ty.as_str(), a.comment.as_str())).collect();
    assert_eq!(got, [("role", "z, b, c, d"), ("role[]", "z, b, c, d")]);
}

#[test]
fn down_sections_are_not_replayed() {
    for (up, down) in [("-- migrate:up", "-- migrate:down"), ("-- +goose Up", "-- +goose Down")] {
        let m = model(&format!("{up}\nCREATE TABLE a (x int);\n{down}\nDROP TABLE a;\n{up}\nCREATE TABLE b (x int);\n"));
        assert_eq!(names(&m), ["a", "b"]);
    }
}

#[test]
fn statement_breakpoints_blocks_and_placeholders_from_migration_tools() {
    let m = model(
        "CREATE TABLE ${schema}.a (id int PRIMARY KEY)\n--> statement-breakpoint\nCREATE TABLE b (a int)\n--> statement-breakpoint\nDO $$ BEGIN\n ALTER TABLE b ADD FOREIGN KEY (a) REFERENCES a;\nEXCEPTION WHEN duplicate_object THEN null;\nEND $$;",
    );
    assert_eq!(names(&m), ["a", "b"]);
    assert_eq!(m.rels.len(), 1);
}

#[test]
fn the_preamble_drizzle_kit_export_prints_does_not_hide_the_first_table() {
    let m = model("Reading config file '/app/drizzle.config.ts'\nReading schema files:\n/app/src/schema.ts\n\nCREATE TABLE \"a\" (\"x\" int);\nCREATE TABLE \"b\" (\"x\" int);");
    assert_eq!(names(&m), ["a", "b"]);
}
