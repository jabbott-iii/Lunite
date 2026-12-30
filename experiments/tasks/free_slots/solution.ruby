def minutes(time)
  hours, rest = time.split(":").map(&:to_i)
  hours * 60 + rest
end

def free_slots(busy, start, stop, length)
  slots = []
  free = start
  (busy.sort + [[stop, stop]]).each do |from, to|
    from = [from, stop].min
    slots << [free, from] if minutes(from) - minutes(free) >= length
    free = [free, to].max
  end
  slots
end
