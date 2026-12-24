// Menus of extensions on rows that only the window draws: of the debugger, of
// tests, and of their messages. Rows that are alike for the conditions share a
// menu. A row carries its number, and the menus go to the window beside them.
const MOST = 500;

export function createPlaceMenus({ menus, send, execute }) {
  const places = new Map();

  /** `find` turns what the window says about a row into the names for conditions and the arguments of a command. */
  function add(name, find) {
    const keys = menus.placeKeys(name);
    let known = new Map(), rows = [], entries = [], sent = '[]';
    const place = {
      find,
      /** Whether an extension has something here. */
      used: !!keys,
      /** All rows are about to be replaced. */
      begin() {
        if (rows.length > MOST / 2) known = new Map(), rows = [], entries = [];
      },
      number(values) {
        if (!keys) return;
        const key = JSON.stringify(keys.map(key => values[key]));
        if (!known.has(key) && rows.length < MOST) {
          known.set(key, rows.push(values) - 1);
          entries.push(menus.place(name, values));
        }
        return known.get(key);
      },
      /** Rows that are always there. Each has its own number, also if two are alike. */
      fix(list) {
        if (keys) for (const values of list) rows.push(values), entries.push([]);
      },
      flush() {
        const text = JSON.stringify(entries);
        if (text === sent) return;
        sent = text;
        send({ type: 'rowMenus', place: name, menus: entries });
      },
      refresh() {
        entries = rows.map(values => menus.place(name, values));
        place.flush();
      },
    };
    places.set(name, place);
    return place;
  }

  return {
    add,
    refresh() { for (const place of places.values()) place.refresh(); },
    /** The menu of one row, for places where the window asks as it opens. */
    async ask({ id, place, target }) {
      const found = await places.get(place)?.find(target ?? {});
      send({ type: 'rowMenu', id, items: found ? menus.place(place, found.values) : [] });
    },
    /** A menu can stay open while its row or a condition changes. */
    async run({ place, command, target }) {
      const found = await places.get(place)?.find(target ?? {});
      if (found && menus.enabledCommand(menus.place(place, found.values), command)) return execute(command, found.args);
    },
  };
}
