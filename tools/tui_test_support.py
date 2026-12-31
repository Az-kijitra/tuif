"""Shared VT reconstruction and isolated settings for Windows ConPTY UI checks."""

import codecs
import os
import re
import time
import unicodedata


class Screen:
    """Minimal VT screen used for assertions; supports tuif/ConPTY output."""

    def __init__(self, width=120, height=28):
        self.width, self.height = width, height
        self.cells = [[" "] * width for _ in range(height)]
        self.x = self.y = 0
        self.pending = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")

    def feed(self, data):
        text = self.pending + self.decoder.decode(data)
        self.pending = ""
        index = 0
        while index < len(text):
            char = text[index]
            if char == "\x1b":
                if index + 1 == len(text):
                    break
                if text[index + 1] == "[":
                    match = re.match(r"\x1b\[([0-?]*)([ -/]*)([@-~])", text[index:])
                    if not match:
                        break
                    self.csi(match[1], match[3])
                    index += len(match[0])
                    continue
                if text[index + 1] == "]":
                    end = re.search(r"\x07|\x1b\\", text[index + 2:])
                    if not end:
                        break
                    index += 2 + end.end()
                    continue
                index += 2
                continue
            if char == "\r":
                self.x = 0
            elif char == "\n":
                self.y += 1
                if self.y >= self.height:
                    self.cells.pop(0)
                    self.cells.append([" "] * self.width)
                    self.y = self.height - 1
            elif char == "\b":
                self.x = max(0, self.x - 1)
            elif ord(char) >= 32:
                width = 0 if unicodedata.combining(char) else 2 if unicodedata.east_asian_width(char) in "WF" else 1
                if self.x >= self.width:
                    self.x, self.y = 0, min(self.height - 1, self.y + 1)
                self.cells[self.y][self.x] = char
                self.x += width
            index += 1
        self.pending = text[index:]

    def csi(self, raw, command):
        if raw.startswith("?"):
            return
        values = [int(v or 0) for v in raw.split(";")]
        n = values[0] or 1
        if command in "Hf":
            self.y = min(self.height - 1, max(0, n - 1))
            self.x = min(self.width - 1, max(0, (values[1] if len(values) > 1 else 1) - 1))
        elif command == "A": self.y = max(0, self.y - n)
        elif command == "B": self.y = min(self.height - 1, self.y + n)
        elif command == "C": self.x = min(self.width - 1, self.x + n)
        elif command == "D": self.x = max(0, self.x - n)
        elif command == "G": self.x = min(self.width - 1, max(0, n - 1))
        elif command == "d": self.y = min(self.height - 1, max(0, n - 1))
        elif command == "J":
            for y in range(self.height):
                for x in range(self.width):
                    if values[0] in (2, 3) or (values[0] == 0 and (y, x) >= (self.y, self.x)) or (values[0] == 1 and (y, x) <= (self.y, self.x)):
                        self.cells[y][x] = " "
        elif command == "K":
            start, end = (0, self.width) if values[0] == 2 else (0, self.x + 1) if values[0] == 1 else (self.x, self.width)
            self.cells[self.y][start:end] = [" "] * (end - start)
        elif command == "X":
            end = min(self.width, self.x + n)
            self.cells[self.y][self.x:end] = [" "] * (end - self.x)

    def lines(self):
        return ["".join(row) for row in self.cells]


def environment(output, confirm=True, trash=False):
    appdata = output / "appdata"
    config = appdata / "tuif"
    config.mkdir(parents=True)
    (config / "config.toml").write_text(
        f"[general]\nconfirm_delete = {str(confirm).lower()}\ndelete_to_trash = {str(trash).lower()}\n[layout]\nicons = 'ascii'\n", encoding="utf-8")
    env = dict(os.environ, APPDATA=str(appdata), TERM="xterm-256color")
    env.pop("TUIF_CONFIG_DIR", None)
    env.pop("NO_COLOR", None)
    return env


def finish(terminal):
    terminal.send(b"q")
    terminal.wait()
    data = bytes(terminal.data)
    assert b"\x1b[?1049l" in data and b"\x1b[?25h" in data



class TerminalUi:
    def __init__(self, terminal):
        self.terminal, self.screen, self.offset = terminal, Screen(), 0

    def refresh(self):
        data = bytes(self.terminal.data)
        self.screen.feed(data[self.offset:])
        self.offset = len(data)
        return self.screen.lines()

    def wait(self, text, timeout=15):
        deadline = time.perf_counter() + timeout
        while time.perf_counter() < deadline:
            lines = self.refresh()
            if any(text in line for line in lines):
                return lines
            time.sleep(.01)
        raise TimeoutError(f"Missing {text!r}: {self.screen.lines()!r}")

    def send(self, data):
        self.terminal.send(data)

    def replace_input(self, previous, value):
        self.send(b"\x7f" * len(previous) + value.encode("utf-8"))

    def search(self, query):
        self.send(b"/")
        self.wait("Search Filter")
        self.send(query.encode("utf-8") + b"\r")
        time.sleep(.15)

    def clear_search(self):
        self.send(b"/")
        self.wait("Search Filter")
        self.send(b"\x1b")
        time.sleep(.15)

