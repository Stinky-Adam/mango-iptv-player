"""How the window of the Mac installer looks. Finder keeps that in a file on the disk itself."""
import sys
from pathlib import Path

from ds_store import DSStore
from mac_alias import Alias, Bookmark

disk, app = Path(sys.argv[1]), sys.argv[2]
background = str(disk / ".background" / "background.tiff")
with DSStore.open(str(disk / ".DS_Store"), "w+") as store:
    store["."]["vSrn"] = ("long", 1)
    store["."]["bwsp"] = {
        "ShowStatusBar": False, "ShowToolbar": False, "ShowTabView": False, "ShowPathbar": False, "ShowSidebar": False,
        "ContainerShowSidebar": False, "SidebarWidth": 0, "PreviewPaneVisibility": False,
        # The title bar comes on top of the picture's 440.
        "WindowBounds": "{{300, 300}, {660, 468}}",
    }
    store["."]["icvp"] = {
        "viewOptionsVersion": 1, "backgroundType": 2, "backgroundImageAlias": Alias.for_file(background).to_bytes(),
        "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
        "arrangeBy": "none", "iconSize": 112.0, "textSize": 13.0, "labelOnBottom": True,
        "showIconPreview": True, "showItemInfo": False, "gridSpacing": 100.0, "gridOffsetX": 0.0, "gridOffsetY": 0.0,
        "scrollPositionX": 0.0, "scrollPositionY": 0.0,
    }
    store["."]["pBBk"] = Bookmark.for_file(background)
    store["."]["icvl"] = ("type", b"icnv")
    store[app]["Iloc"] = (180, 172)
    store["Applications"]["Iloc"] = (480, 172)
