#!/usr/bin/env python3
"""Compatibility entry point for older Slint shell builds."""

import os
from pathlib import Path
import sys

launcher = Path(__file__).resolve().with_name("mrflow-router")
os.execv(str(launcher), [str(launcher), *sys.argv[1:]])
