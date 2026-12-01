#!/usr/bin/env python3
"""Module docstring."""
import os

@dataclass
class Point:
    x: float = 1.5e3
    def show(self, name):
        raw = r"C:\dir\" + rf"{name}\d" + f"{self.x:.2f} {{literal}}"
        return b'bytes\n' + 'single'  # comment
