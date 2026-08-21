import math
import random


class KarmicSampler:
    def __init__(self, half_life_hours=6.0, popularity_penalty=0.02, rng=None):
        self.half_life_hours = max(0.05, float(half_life_hours))
        self.popularity_penalty = float(popularity_penalty)
        self.rng = rng or random.Random()

    def _weight(self, item, now):
        age_hours = max(0.0, (now - (item.last_picked or 0.0)) / 3600.0)
        x = (age_hours / self.half_life_hours) - 1.0
        freshness = 1.0 / (1.0 + math.exp(-4.0 * x))
        weight = 0.002 + 0.998 * freshness
        if self.popularity_penalty > 0 and item.pick_count:
            weight /= 1.0 + self.popularity_penalty * item.pick_count
        return weight

    def sample(self, items, n, now):
        if n <= 0 or not items:
            return []
        n = min(n, len(items))
        pool = list(items)
        weights = [self._weight(it, now) for it in pool]
        picked = []
        for _ in range(n):
            roll = self.rng.random() * sum(weights)
            acc = 0.0
            chosen = len(pool) - 1
            for i, w in enumerate(weights):
                acc += w
                if roll <= acc:
                    chosen = i
                    break
            picked.append(pool[chosen])
            del pool[chosen]
            del weights[chosen]
        return picked
