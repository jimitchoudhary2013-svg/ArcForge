// Amazon Games and itch keep their lists in SQLite files. See make-games.ps1.
import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";

if (!process.env.GITHUB_ACTIONS) throw new Error("Only for GitHub Actions.");

function create(file, statements) {
  mkdirSync(dirname(file), { recursive: true });
  const database = new DatabaseSync(file);
  for (const statement of statements) database.exec(statement);
  database.close();
}

create(join(process.env.LOCALAPPDATA, "Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite"), [
  "CREATE TABLE DbSet (Id TEXT, ProductTitle TEXT, InstallDirectory TEXT, Installed INTEGER)",
  String.raw`INSERT INTO DbSet VALUES
    ('amzn1.sample.1', 'Signal Ridge', 'C:\Amazon Games\Library\Signal Ridge', 1),
    ('amzn1.sample.2', 'Not Installed Here', 'C:\Amazon Games\Library\Signal Ridge', 0)`,
]);

create(join(process.env.APPDATA, "itch/db/butler.db"), [
  "CREATE TABLE caves (id TEXT, game_id INTEGER, install_location_id TEXT, install_folder_name TEXT, custom_install_folder TEXT, verdict JSON, installed_size INTEGER)",
  "CREATE TABLE games (id INTEGER, title TEXT, classification TEXT)",
  "CREATE TABLE install_locations (id TEXT, path TEXT)",
  String.raw`INSERT INTO install_locations VALUES ('loc', 'C:\itch')`,
  "INSERT INTO games VALUES (1, 'Little Lighthouse', 'game'), (2, 'Some Tileset', 'assets')",
  `INSERT INTO caves VALUES
    ('c1', 1, 'loc', 'little-lighthouse', NULL, '{"candidates":[{"path":"LittleLighthouse.exe","flavor":"windows"}]}', 5000),
    ('c2', 2, 'loc', 'little-lighthouse', NULL, NULL, 10)`,
]);
