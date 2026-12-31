"""Deterministic non-musical test signals. Only Python's standard library is needed."""
from math import exp, pi, sin, tanh, tau
from pathlib import Path
from random import Random
from struct import pack
import wave

RATE = 44100


def generate(name, duration):
    random = Random(73511)
    signal = []
    low = mid = 0.0
    for i in range(round(duration * RATE)):
        t = i / RATE
        white = random.uniform(-1, 1)
        low += (0.016 + 0.009 * sin(tau * t)) * (white - low)
        mid += 0.24 * (white - mid)
        if name == 'button':
            # A single short UI confirmation pulse with a quiet upper partial.
            p = tau * 880 * t
            y = (sin(p) + 0.18 * sin(2 * p)) * (1 - exp(-900 * t)) * exp(-22 * t)
        elif name == 'laser':
            # Integrate an exponential pitch sweep analytically.
            p = tau * (130 * t + 283 * (1 - exp(-12 * t)))
            y = (sin(p) + 0.19 * sin(2 * p) + 0.06 * white) * exp(-6 * t)
        elif name == 'explosion':
            # A clipped pressure transient, rumble and two late reflections.
            y = tanh(3.2 * (low + mid * exp(-7 * t))) * exp(-2.9 * t)
            y += 0.42 * white * exp(-52 * t)
            for delay in (0.073, 0.139):
                if t > delay:
                    y += 0.16 * signal[i - round(delay * RATE)]
        elif name == 'wind':
            gust = 0.58 - 0.32 * sin(5 * t + 0.4) + 0.09 * sin(19 * t)
            y = gust * (low + mid * (0.045 + 0.28 * gust))
        else:
            # An accelerating arc followed by a noisy release and shimmering tail.
            u = min(t, 0.44)
            p = tau * (380 * t + 1850 * (u**3 / 3 + (t - u) * u**2))
            after = max(0, t - u)
            y = (u / 0.44)**1.8 * exp(-4.7 * after) * (
                0.58 * sin(p) + 0.20 * sin(2.03 * p + 2 * sin(29 * t))
                + 0.14 * sin(3.99 * p) * (0.5 + 0.5 * sin(81 * t)) + 0.3 * mid)
            if after > 0:
                y += 0.7 * white * exp(-33 * after)
        signal.append(y)
    scale = 25500 / max(map(abs, signal))
    with wave.open(str(Path(__file__).with_name(name + '.wav')), 'wb') as out:
        out.setparams((1, 2, RATE, 0, 'NONE', 'not compressed'))
        for i, x in enumerate(signal):
            edge = 0.06 if name == 'wind' else 0.001
            fade = min(1, i / (RATE * edge), (len(signal) - 1 - i) / (RATE * max(0.015, edge)))
            out.writeframesraw(pack('<h', round(x * scale * fade)))


if __name__ == '__main__':
    for effect, seconds in [('button', .26), ('laser', .59), ('explosion', 1.42),
                            ('wind', 2.2), ('magic', 1.31)]:
        generate(effect, seconds)
