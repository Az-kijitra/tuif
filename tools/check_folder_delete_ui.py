"""Folder deletion regression through a real ConPTY; generated files only."""
import argparse
import ctypes as c
import hashlib
import json
from pathlib import Path
import time
from measure_performance import Terminal, close_handle, w, win_api
from tui_test_support import TerminalUi, environment, finish

open_file = win_api('CreateFileW', [w.LPCWSTR,w.DWORD,w.DWORD,c.c_void_p,w.DWORD,w.DWORD,w.HANDLE],w.HANDLE)


def case(exe, output, locked):
    root = output / 'files'
    target = root / '00-folder'
    (target / 'nested' / 'empty').mkdir(parents=True)
    (target / 'nested' / 'child.txt').write_bytes(b'child')
    (target / 'top.txt').write_bytes(b'top')
    (root / 'keep.txt').write_bytes(b'keep')
    lock = None
    try:
        if locked:
            lock = open_file(str(target),0x80000000,3,None,3,0x02000000,None)
            if lock == w.HANDLE(-1).value:
                raise c.WinError(c.get_last_error())
        with Terminal([exe,root],environment(output,trash=True),root) as terminal:
            ui = TerminalUi(terminal)
            ui.wait('Items: 2')
            ui.send(b'\x1b[3~')
            ui.wait('[ Cancel ]')
            ui.wait('Move 1 item(s) to Trash?')
            assert any('00-folder' in line for line in ui.refresh())
            ui.send(b'\r')
            lines = ui.wait('0 succeeded / 1 failed' if locked else '1 succeeded / 0 failed')
            assert target.exists() == locked
            if locked:
                assert (target/'top.txt').read_bytes() == b'top'
                assert (target/'nested/child.txt').read_bytes() == b'child'
                assert (target/'nested/empty').is_dir()
            assert (root/'keep.txt').read_bytes() == b'keep'
            (output/'result-screen.txt').write_text('\n'.join(lines),encoding='utf-8')
            ui.send(b'/')
            ui.wait('Search Filter')
            ui.send(b'\x1b')
            time.sleep(.15)
            finish(terminal)
        (output/'terminal.vt').write_bytes(bytes(terminal.data))
        return {'folder_in_use':locked,'folder_removed':not target.exists(),
                'contents_preserved_on_failure':locked,'input_resumed':True,'terminal_restored':True}
    finally:
        if lock is not None:
            close_handle(lock)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--exe',required=True,type=Path)
    parser.add_argument('--output',required=True,type=Path)
    args=parser.parse_args()
    exe,output=args.exe.resolve(),args.output.resolve()
    if not output.is_relative_to(Path(__file__).resolve().parent.parent/'target'):
        parser.error('Use an output directory under target/')
    output.mkdir(parents=True,exist_ok=False)
    report={'exe_sha256':hashlib.sha256(exe.read_bytes()).hexdigest(),'viewport':[120,28]}
    report['normal']=case(exe,output/'normal',False)
    report['locked']=case(exe,output/'locked',True)
    (output/'report.json').write_text(json.dumps(report,indent=2),encoding='utf-8')
    print(json.dumps(report,indent=2))


if __name__ == '__main__':
    main()
