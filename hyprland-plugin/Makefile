# Builds omarchly-capture.so against the installed Hyprland headers.
CXXFLAGS ?= -O2
PKGS = hyprland pixman-1 libdrm

all: omarchly-capture.so

omarchly-capture.so: main.cpp
	$(CXX) -shared -fPIC -std=c++2c $(CXXFLAGS) $$(pkg-config --cflags $(PKGS)) -o $@ $<

.PHONY: all
