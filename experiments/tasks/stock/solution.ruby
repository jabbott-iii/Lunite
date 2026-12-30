class Stock
  def initialize
    @counts = Hash.new(0)
    @changes = []
  end

  def add(item, n)
    raise "bad amount: #{n}" if n < 1
    @counts[item] += n
    @changes << [item, n]
  end

  def take(item, n)
    raise "bad amount: #{n}" if n < 1
    raise "only #{count(item)} of #{item} left" if count(item) < n
    @counts[item] -= n
    @changes << [item, -n]
    count(item)
  end

  def count(item)
    @counts[item]
  end

  def undo
    return false if @changes.empty?
    item, n = @changes.pop
    @counts[item] -= n
    true
  end

  def report
    held = @counts.select { |_, n| n > 0 }
    held.sort.map { |item, n| "#{item}: #{n}" }.join("\n")
  end
end
