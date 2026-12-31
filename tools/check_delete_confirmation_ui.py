"""Real ConPTY checks with generated files; intentionally writes the OS file clipboard.

Use only with user authorization to overwrite clipboard contents. Terminal settings
are never changed. Output must be a fresh directory below this workspace's target/.
"""
import argparse
import hashlib
import json
from pathlib import Path
import time

from measure_performance import Terminal
from tui_test_support import TerminalUi, environment, finish


def wait_for(ui, predicate, timeout=15):
    deadline = time.perf_counter() + timeout
    while time.perf_counter() < deadline:
        lines = ui.refresh()
        if predicate(lines):
            return lines
        time.sleep(.01)
    raise TimeoutError(str(ui.refresh()))


def go(ui, path):
    ui.send(b'\x0c')
    ui.wait('Path')
    # Path prompt starts with current directory prefilled.
    ui.send(b'\x7f' * 1000 + str(path).encode('utf-8') + b'\r')
    wait_for(ui, lambda lines: str(path) in lines[1])
    time.sleep(.1)


def dialog(ui, permanent=False):
    ui.send(b'\x1b[3;2~' if permanent else b'\x1b[3~')
    return wait_for(ui, lambda lines: any('[ Delete ]' in line and '[ Cancel ]' in line for line in lines)
                    and any('This cannot be undone.' in line for line in lines) == permanent)


def click(ui, label, lines):
    y, line = next((y, line) for y, line in enumerate(lines) if label in line)
    x = line.index(label) + 2
    ui.send(f'\x1b[<0;{x+1};{y+1}M\x1b[<0;{x+1};{y+1}m'.encode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--exe', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    output, exe = args.output.resolve(), args.exe.resolve()
    workspace = Path(__file__).resolve().parent.parent
    if not output.is_relative_to(workspace / 'target'):
        parser.error('Output must be below target/')
    output.mkdir(parents=True, exist_ok=False)
    source, copied, moved = [output / name for name in ['source', 'copied', 'moved']]
    for folder in [source, copied, moved]:
        folder.mkdir()
    name, payload = 'generated-delete-test.txt', b'tuif generated copy/move/delete verification'
    (source / name).write_bytes(payload)
    report = {'exe_sha256': hashlib.sha256(exe.read_bytes()).hexdigest(),
              'windows_terminal_settings_modified': False, 'viewport': [120, 28]}
    with Terminal([exe, source], environment(output, trash=True), source) as terminal:
        ui = TerminalUi(terminal)
        ui.wait('Items: 1')
        ui.send(b'\x01\x03')  # Ctrl+A, Ctrl+C
        ui.wait('Yanked 1 item(s)')
        go(ui, copied)
        ui.send(b'\x16')  # Ctrl+V
        ui.wait('Transfer complete:')
        assert (source / name).read_bytes() == (copied / name).read_bytes() == payload
        report['ctrl_a_c_v_copy'] = True
        ui.send(b'\x18')  # Ctrl+X
        ui.wait('Cut 1 item(s)')
        go(ui, moved)
        ui.send(b'\x16')
        ui.wait('Transfer complete:')
        assert not (copied / name).exists() and (moved / name).read_bytes() == payload
        report['ctrl_x_v_move'] = True
        lines = dialog(ui)
        assert any('Move to Recycle Bin' in line for line in lines)
        assert any(name in line for line in lines)
        (output / 'trash-dialog.txt').write_text('\n'.join(lines), encoding='utf-8')
        ui.send(b'\t\r')
        wait_for(ui, lambda lines: not any('[ Delete ]' in line for line in lines))
        assert (moved / name).exists()
        report['tab_enter_cancel'] = True
        lines = dialog(ui, permanent=True)
        (output / 'permanent-dialog.txt').write_text('\n'.join(lines), encoding='utf-8')
        click(ui, '[ Cancel ]', lines)
        wait_for(ui, lambda lines: not any('[ Delete ]' in line for line in lines))
        assert (moved / name).exists()
        report['shift_delete_and_mouse_cancel'] = True
        dialog(ui, permanent=True)
        ui.send(b'\x1b')
        wait_for(ui, lambda lines: not any('[ Delete ]' in line for line in lines))
        assert (moved / name).exists()
        report['esc_cancel'] = True
        lines = dialog(ui, permanent=True)
        click(ui, '[ Delete ]', lines)
        ui.wait('Delete complete: 1 succeeded / 0 failed')
        assert not (moved / name).exists() and (source / name).read_bytes() == payload
        report['mouse_delete'] = True
        # Files list and prompt still work after completion.
        ui.send(b'/')
        ui.wait('Search Filter')
        ui.send(b'\x1b')
        wait_for(ui, lambda lines: not any('Search Filter' in line for line in lines))
        report['input_resumed'] = True
        finish(terminal)
        report['terminal_restored'] = True
    (output / 'terminal.vt').write_bytes(bytes(terminal.data))
    (output / 'report.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
