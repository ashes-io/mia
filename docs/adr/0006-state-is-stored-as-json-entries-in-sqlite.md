# State is stored as JSON entries in SQLite

One SQLite database holds everything but the bots' Markdown files. Each kind of thing has its own table, and each entry is the domain type as JSON. A column exists only where the database itself has to find, order or connect entries: ids, the session of an event, the automation of a run. Mia loads all of it at startup and works in memory, so there is nothing else to query.

A new field with a default therefore needs no migration. Any other change of the format is a new numbered step that is applied in one transaction, and a database with more steps than Mia knows is refused.

## Considered options

- **A column for every field**: each growth of a domain type would need a migration and a mapping in both directions, for queries nobody makes.
- **One JSON file for each kind**: simple to read, but a message, its chain and the item it hands over could not be saved together.

## Consequences

- A domain type that changes its JSON form breaks old databases. The test that opens a database in the first format shows this.
- SQLite enforces only what the tables express, such as unique item numbers. All other rules belong to the domain.
- Only one Mia can use the database at a time, because it holds SQLite's exclusive lock while it runs.
