// Stands in for Cloudflare D1 in tests, backed by Node's own SQLite, so the
// service's real SQL runs.
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";

export function database() {
  const db = new DatabaseSync(":memory:");
  db.exec(readFileSync(new URL("../schema.sql", import.meta.url), "utf8"));
  return {
    raw: db,
    prepare(sql) {
      const statement = db.prepare(sql);
      const bound = (...args) => ({
        first: async () => statement.get(...args) ?? null,
        all: async () => ({ results: statement.all(...args) }),
        run: async () => statement.run(...args),
      });
      return { bind: bound, ...bound() };
    },
  };
}
