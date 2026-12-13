"""Match the native 960 x 540 proposal mask and integer crop origins."""

import cv2


def candidates(rgb, *, color=True):
    mask = cv2.inRange(rgb, (146,) * 3, (255,) * 3)
    if color:
        # A saturated ball can be darker than the mat in two channels.
        mean = cv2.blur(rgb, (29, 29), borderType=cv2.BORDER_REPLICATE)
        diff = cv2.subtract(rgb, mean)
        for channel in range(3):
            src = cv2.extractChannel(rgb, channel)
            delta = cv2.extractChannel(diff, channel)
            mask |= (src >= 82) & (delta >= 34)
    stats = cv2.connectedComponentsWithStats(mask, connectivity=4)[2][1:]
    boxes = []
    for x, y, w, h, n in stats.tolist():
        if n >= 10 and 3 <= w <= 28 and 3 <= h <= 28 and w <= 3 * h and h <= 3 * w:
            # Offsets are relative to the midpoint of the 32 x 32 input.
            boxes.append((n, x + w // 2 - 0.5, y + h // 2 - 0.5))
    boxes.sort(key=lambda b: -b[0])
    return [(x, y) for _, x, y in boxes[:24]]
