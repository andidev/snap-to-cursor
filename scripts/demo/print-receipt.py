#!/usr/bin/env python3
"""Print the demo receipt on an Epson TM-T88V over USB (ESC/POS).

Used for the README / website agent clip: Claude prints this, then asks for a
photo of it with SnapToCursor's request_photo and checks what came out.

    pip install python-escpos pyusb        # libusb from Homebrew on macOS
    DYLD_LIBRARY_PATH=/opt/homebrew/lib python3 scripts/demo/print-receipt.py [--wrong-total]

--wrong-total prints a total that doesn't match the lines, so the agent has a
mistake to find on camera.
"""
import sys

from escpos.printer import Usb

EPSON_VENDOR, TM_T88V_PRODUCT = 0x04B8, 0x0E02

ITEMS = [("Coffee", 35.00), ("Cinnamon bun", 42.00), ("Orange juice", 52.00)]


def main() -> None:
    wrong_total = "--wrong-total" in sys.argv[1:]
    total = sum(price for _, price in ITEMS) + (10.00 if wrong_total else 0)

    p = Usb(EPSON_VENDOR, TM_T88V_PRODUCT, profile="TM-T88V")
    p.set(align="center", bold=True, custom_size=True, width=2, height=2)
    p.text("CORNER CAFE\n")
    p.set(align="center")
    p.text("Receipt #1042\n\n")

    p.set(align="left", double_height=True)
    for name, price in ITEMS:
        p.text(f"{name:<30}{price:>12.2f}\n")
    p.set(align="left")
    p.text("-" * 42 + "\n")
    p.set(align="left", bold=True, double_height=True)
    p.text(f"{'TOTAL':<30}{total:>12.2f}\n\n")

    p.set(align="center")
    p.text("Thank you!\n\n\n")
    p.cut()
    p.close()


if __name__ == "__main__":
    main()
