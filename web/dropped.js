// Finds the files in what was dropped on the page.

/**
 * Every dropped file with its path, folders read to the bottom.
 * @param isWanted decides by its name whether a file inside a folder counts
 */
export async function dropped(items, isWanted) {
  // The browser forgets the items once the event is over, so nothing may wait before this.
  const given = [...items]
    .filter((item) => item.kind === "file")
    .map((item) => [item.webkitGetAsEntry(), item.getAsFile()]);
  const found = given.map(([entry, file]) =>
    entry?.isDirectory ? inside(entry, isWanted) : [{ file, path: file.name }],
  );
  return (await Promise.all(found)).flat();
}

async function inside(folder, isWanted) {
  const reader = folder.createReader();
  const entries = [];
  // Each call returns only some of them, and none at the end.
  for (let some; (some = await new Promise((ok, no) => reader.readEntries(ok, no))).length; ) {
    entries.push(...some);
  }
  const wanted = entries.filter(
    ({ name, isDirectory }) => !name.startsWith(".") && (isDirectory || isWanted(name)),
  );
  const found = wanted.map(async (entry) => {
    if (entry.isDirectory) return inside(entry, isWanted);
    const file = await new Promise((ok, no) => entry.file(ok, no));
    return [{ file, path: entry.fullPath.slice(1) }];
  });
  return (await Promise.all(found)).flat();
}
