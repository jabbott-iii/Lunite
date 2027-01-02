-- How much light passes through a layer of fog, from the random paths of single photons. A step that
-- isn't a path's last calls functions of `math` eight times.
math.randomseed(7)
local passed, turned, swallowed, farthest = 0, 0, 0, 0.0
for photon = 0, 30000 - 1 do
  local depth, side, angle = 0.0, 0.0, 0.0
  while true do
    local step = -math.log(1 - math.random())
    depth, side = depth + step * math.cos(angle), side + step * math.sin(angle)
    if depth < 0 then turned = turned + 1 break end
    if depth > 5 then
      passed, farthest = passed + 1, math.max(farthest, math.abs(side))
      break
    end
    if math.random() < 0.05 then swallowed = swallowed + 1 break end
    angle = angle + 2 * math.atan(0.3 * math.tan(math.pi * (math.random() - 0.5)))
  end
end
print(passed, turned, swallowed, ("%.6f"):format(farthest))
