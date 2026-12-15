"""Propose a level simulator-screen hem for the offline burst replay."""

import numpy as np


def _support(x, y, line):
    x0, y0, x1, y1 = line
    if x1 - x0 < 150 or abs(y1 - y0) > 0.35 * (x1 - x0):
        return None
    slope = (y1 - y0) / (x1 - x0)
    intercept = y0 - slope * x0
    # Extend short Hough segments across interruptions, e.g. a shaft. Only
    # count each column once. A textured area can have many edges per column.
    for tolerance in (5, 3):
        keep = np.abs(y - slope * x - intercept) < tolerance
        cols, idx = np.unique(x[keep], return_index=True)
        if len(cols) < 220:
            return None
        slope, intercept = np.polyfit(cols, y[keep][idx], 1)
    left, right = np.percentile(cols, [3, 97])
    if right - left < 245 or len(cols) < 0.60 * (right - left):
        return None
    return len(cols), slope, intercept, left, right


def propose_screen(frame, center):
    """Return two seeds on the 960 × 540 grid, or raise on weak/ambiguous evidence.

    Only use when the operator confirms a bright, level physical screen over
    a darker floor. A wall or another straight edge can look just like a hem.
    No previous heading, ball trajectory or reference shot enters this search.
    """
    import cv2

    ball = np.asarray(center, dtype=float)
    if ball.shape != (2,) or not ((ball >= 0) & (ball < [960, 540])).all():
        raise ValueError("Expected resting ball in analysis pixels")
    if frame.dtype != np.uint8 or frame.shape not in ((1080, 1920, 3), (540, 960, 3)):
        raise ValueError("Expected a 1x or 2x BGR frame")
    if frame.shape[0] == 1080:
        frame = cv2.resize(frame, (960, 540))
    gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY).astype(np.float32)
    gray = cv2.GaussianBlur(gray, (5, 5), 0.75)
    # Find the crossing into local floor brightness. The sharpest gradient
    # often belongs to the projected image several pixels above the hem.
    avg = cv2.blur(gray, (3, 9))
    above, below = avg[:-30], avg[26:-4]
    y, x = np.nonzero(
        (above > 50)
        & (below < 94)
        & (above - below > 24)
        & (gray[14:-16] - gray[16:-14] > 6)
        & (gray[16:-14] < below + 7)
        & (gray[15:-15] >= below + 7)
    )
    y += 16
    mask = np.zeros_like(gray, dtype=np.uint8)
    mask[y, x] = 255
    lines = cv2.HoughLinesP(mask, 1, np.pi / 720, 75, minLineLength=150, maxLineGap=55)
    candidates = []
    if lines is not None:
        for line in lines.reshape(-1, 4):
            if (match := _support(x, y, line)) is not None:
                # The near edge of a bright mat also crosses into darkness.
                # The distant screen must be clearly beyond the resting ball.
                _, m, b, _, _ = match
                if m * ball[0] + b < ball[1] - 30:
                    candidates.append(match)
    if not candidates:
        raise ValueError("No continuous bright screen above a dark floor")
    count, slope, intercept, left, right = max(candidates)
    limits = np.array([left, right])
    rows = slope * limits + intercept
    for n, m, b, _, _ in candidates:
        if n >= 0.75 * count and np.max(abs(rows - m * limits - b)) > 6:
            raise ValueError("Competing screen edges")
    return tuple(zip(limits, rows, strict=True))
