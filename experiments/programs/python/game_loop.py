import math
from dataclasses import dataclass

@dataclass(eq=False)
class Entity:
    name: str
    x: float
    y: float
    health: int
    vx: float = 0
    vy: float = 0

    def update(self, dt):
        self.x += self.vx * dt
        self.y += self.vy * dt

    def hit(self, damage):
        self.health = max(0, self.health - damage)
        return self.health == 0

    def distance(self, other):
        return math.sqrt((self.x - other.x) ** 2 + (self.y - other.y) ** 2)

def step(entities, dt):
    alive = []
    for entity in entities:
        entity.update(dt)
        for other in entities:
            if other is not entity and entity.distance(other) < 1:
                entity.hit(5)
        if entity.health > 0:
            alive.append(entity)
    return alive

player = Entity("player", 0, 0, 20)
bat = Entity("bat", 3, 0, 5)
player.vx = 1
entities = [player, bat]
for _ in range(4):
    entities = step(entities, 1)
for entity in entities:
    print(entity.name, entity.x, entity.health)
