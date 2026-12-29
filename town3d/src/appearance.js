// The host supplies only an ID. All CSS and lighting values are local.
const themes = new Map([
  ['harbor',    ['#ffffff', '#162e36', '#49616a', '#d6e1e3', '#006d68', '#ffffff', '#d9f1ec', 'light', 0xffebca, 0xffdfaa]],
  ['parchment', ['#fffdf8', '#322821', '#695948', '#e3d9c9', '#944420', '#ffffff', '#f9e6d7', 'light', 0xffe3bc, 0xffdc9e]],
  ['iris',      ['#ffffff', '#24233d', '#585975', '#dfdfef', '#5645b4', '#ffffff', '#e9e6ff', 'light', 0xeee1eb, 0xffddbf]],
  ['fjord',     ['#192531', '#eaf3fc', '#a4b9cc', '#324453', '#7ac7ff', '#0b2234', '#233e54', 'dark',  0xc7d9ec, 0xffe3cc]],
  ['orchard',   ['#1b2a24', '#eef7ee', '#adc5b5', '#354940', '#83dda8', '#10271c', '#254937', 'dark',  0xdce6ce, 0xffe4b4]],
  ['ember',     ['#2d2529', '#fff4ed', '#d1b7b2', '#493b40', '#ffa885', '#371c11', '#50342c', 'dark',  0xffd3bf, 0xffd8ae]],
])

export function palette(id) {
  const [surface, ink, muted, border, accent, onAccent, soft, scheme, haze, sunlight] =
    themes.get(id) || themes.get('harbor')
  return { colors: { surface, ink, muted, border, accent, 'on-accent': onAccent, soft }, scheme, haze, sunlight }
}
