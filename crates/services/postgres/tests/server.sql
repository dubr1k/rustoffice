-- Данные для tests/server.rs. Выполнять в базе test от имени её владельца.
CREATE ROLE reader LOGIN PASSWORD 'пароль 1';
CREATE SEQUENCE counter;
GRANT USAGE ON SEQUENCE counter TO reader;
CREATE TABLE sales (
    id bigint PRIMARY KEY,
    product text,
    amount numeric(10, 2),
    day date,
    moment timestamptz,
    paid boolean,
    mark bytea
);
INSERT INTO sales VALUES
    (1, 'Чай', 10.50, '2026-01-01', '2026-01-01 00:00:00+03', true, '\x00ff'),
    (2, 'Кофе', 20, '2026-01-02', '2026-01-02 12:30:00+03', false, NULL),
    (3, NULL, NULL, NULL, NULL, NULL, NULL);
GRANT SELECT, INSERT, DELETE ON sales TO reader;
CREATE SCHEMA "Отдел ""А""";
CREATE VIEW "Отдел ""А""".totals AS SELECT product, sum(amount) AS total FROM sales GROUP BY product;
GRANT USAGE ON SCHEMA "Отдел ""А""" TO reader;
GRANT SELECT ON "Отдел ""А""".totals TO reader;
