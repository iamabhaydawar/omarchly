#!/usr/bin/env python3
"""Reads and works the running app's windows through the accessibility bus.

  ui.py tree                 every widget with a name or text
  ui.py type <name> <text>   fill in a text field
  ui.py click <name>         press a button or flip a switch
"""
import sys, time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

def walk(node, depth=0):
    if node is None or depth > 60:
        return
    yield node, depth
    for i in range(node.get_child_count()):
        yield from walk(node.get_child_at_index(i), depth + 1)

def widgets():
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        yield from walk(desktop.get_child_at_index(i))

def find(name, able):
    until = time.time() + 5
    while time.time() < until:
        for w, _ in widgets():
            try:
                if w.get_name() == name and able(w) and w.get_state_set().contains(Atspi.StateType.SHOWING):
                    return w
            except Exception:
                pass
        time.sleep(0.2)
    sys.exit(f"no {name!r} on screen")

what, args = sys.argv[1], sys.argv[2:]
if what == "tree":
    for w, d in widgets():
        try:
            if w.get_name():
                print("  " * d + w.get_role_name() + ": " + w.get_name())
        except Exception:
            pass
elif what == "type":
    if not find(args[0], lambda w: w.get_editable_text_iface()).set_text_contents(args[1]):
        sys.exit("couldn't type")
elif what == "click":
    # A row's title can have the same name as its switch.
    find(args[0], lambda w: w.get_action_iface() and w.get_action_iface().get_n_actions() and w.get_role_name() != "label").do_action(0)
