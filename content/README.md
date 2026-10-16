# content

Game content (cards, units, enemies, events) lives here as data files, embedded into
`corelight-core` at compile time (`include_str!`), so the engine never does file I/O.
