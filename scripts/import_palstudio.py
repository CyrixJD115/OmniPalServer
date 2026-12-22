"""Generate the small, offline PalDefender index from PalStudio's data/json."""
import argparse
import json
import math
import re
from pathlib import Path

OUTPUT = Path(__file__).resolve().parents[1] / 'backend/omnipal-api/src/api/pd_commands/game.json'


def records(root, name):
    data = json.loads((root / f'{name}.json').read_text(encoding='utf-8-sig'))
    labels = json.loads((root / f'l10n/en/{name}.json').read_text(encoding='utf-8-sig'))
    for key, row in sorted(data.items()):
        if not row.get('disabled'):
            yield key, row, labels.get(key, {}).get('localized_name') or key


def generate(root):
    index = {key: [] for key in ('item', 'pal', 'npc', 'egg', 'tech', 'location')}
    for key, row, name in records(root, 'items'):
        index['item'].append(dict(id=key, name=name))
        # Only the elemental eggs in the command reference are accepted.
        if re.fullmatch(r'PalEgg_(Dark|Dragon|Earth|Electricity|Fire|Ice|Leaf|Normal|Water)_0[1-5]', key):
            index['egg'].append(dict(id=key, name=name))
    for key, row, name in records(root, 'pals'):
        index['pal' if row['is_pal'] else 'npc'].append(dict(id=key, name=name))
    for key, row, name in records(root, 'technologies'):
        index['tech'].append(dict(id=key, name=name))
    for key, row, name in records(root, 'fast_travel_points'):
        if row['class'] != 'BP_LevelObject_TowerFastTravelPoint_C':
            continue
        # PalStudio geo/utils.ts pixelToGameCoords: the map display inverts Y.
        # Leave height to PalDefender's ground detection, never pass world Z.
        x = math.floor((row['y'] - 157935) / 459 + 0.5)
        y = math.floor((row['x'] + 123930) / 459 + 0.5)
        index['location'].append(dict(id=row['fast_travel_point_id'], name=name, x=x, y=y))
    for kind, entries in index.items():
        if not entries or len({e['id'].lower() for e in entries}) != len(entries):
            raise ValueError(f'Empty index or duplicate IDs in {kind}')
    exp = json.loads((root / 'exp.json').read_text(encoding='utf-8-sig'))
    totals = [exp[str(i)]['TotalEXP'] for i in range(1, len(exp) + 1)]
    if totals[0] != 0 or any(a >= b for a, b in zip(totals, totals[1:])):
        raise ValueError('Invalid cumulative player XP table')
    with OUTPUT.open('w', encoding='utf-8', newline='\n') as out:
        out.write('{\n')
        for kind, entries in index.items():
            print(kind, len(entries))
            out.write(f'  "{kind}": [\n    ')
            out.write(',\n    '.join(json.dumps(e, ensure_ascii=False) for e in entries))
            out.write('\n  ],\n')
        out.write('  "xp": ' + json.dumps(totals) + '\n}\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path, help="Path to PalStudio/data/json")
    generate(parser.parse_args().root)
