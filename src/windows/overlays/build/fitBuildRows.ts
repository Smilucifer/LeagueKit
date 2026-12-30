// Earlier rows get the first claim on spare height. Unmarked content (hotkey,
// gold, death audit, warning titles and first core route) always stays visible.
const priority = [
  "locked", "counter", "enemy", "synergy", "switch", "threats", "starter",
  "counter2", "synergy2", "counter3", "pool", "alternate", "archetypes", "detail", "guide",
];

interface Row {
  element: HTMLElement;
  cost: number;
  parent?: Row;
}

export function fitBuildRows(frame: HTMLElement): HTMLElement[] {
  const shell = frame.parentElement!;
  // Measure the natural stack in one pass. Nothing reads layout again after
  // applying the final visibility.
  let space = shell.getBoundingClientRect().bottom - parseFloat(getComputedStyle(shell).borderBottomWidth)
    - frame.getBoundingClientRect().bottom;
  if (space >= 0) return [];

  const rows = new Map<Element, Row>();
  for (const element of frame.querySelectorAll<HTMLElement>("[data-build-row]")) {
    const container = element.parentElement!;
    const group = container.closest("[data-build-row]");
    const parent = group ? rows.get(group) : undefined;
    const gap = container.childElementCount > 1 ? parseFloat(getComputedStyle(container).rowGap) || 0 : 0;
    const cost = element.getBoundingClientRect().height + parseFloat(getComputedStyle(element).marginTop) + gap;
    // A group's first card pays for the header. Extra cards compete separately.
    if (parent) parent.cost -= cost;
    else space += cost;
    rows.set(element, { element, cost, parent });
  }
  const rank = (row: Row) => priority.indexOf(row.element.dataset.buildRow!);
  const hidden: HTMLElement[] = [];
  for (const row of [...rows.values()].sort((a, b) => rank(a) - rank(b))) {
    if (row.parent?.element.hidden || row.cost > space) {
      row.element.hidden = true;
      hidden.push(row.element);
    } else {
      space -= row.cost;
    }
  }
  return hidden;
}
