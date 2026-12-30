REMOVED = Object.new

class Store
  def initialize
    @layers = [{}]
  end

  def get(path, layers = @layers)
    layer = layers.reverse.find { |layer| layer.key?(path) }
    return nil if layer.nil? || layer[path] == REMOVED
    layer[path]
  end

  def put(path, value)
    @layers.last[path] = value
  end

  def held
    @layers.flat_map(&:keys).uniq.select { |path| get(path) }
  end

  def paths(start)
    held.select { |path| path == start || path.start_with?("#{start}.") }.sort
  end

  def remove(start)
    paths(start).each { |path| put(path, REMOVED) }
  end

  def copy(start, target)
    paths(start).each { |path| put(target + path.delete_prefix(start), get(path)) }
  end

  def count(value)
    held.count { |path| get(path) == value }
  end

  def begin
    @layers << {}
  end

  def finish
    raise "no transaction" if @layers.length == 1
    @layers.pop
  end

  def commit
    finish.each { |path, value| put(path, value) }
  end

  def changes
    raise "no transaction" if @layers.length == 1
    result = []
    @layers.last.keys.sort.each do |path|
      before = get(path, @layers[...-1])
      after = get(path)
      result << [path, before, after] if before != after
    end
    result
  end
end

def run(text)
  store = Store.new
  results = []
  text.split("\n").each do |line|
    command, _, words = line.partition(" ")
    first, _, rest = words.partition(" ")
    case command
    when "set" then store.put(first, rest)
    when "get" then results << store.get(first)
    when "paths" then results << store.paths(first)
    when "count" then results << store.count(words)
    when "changes" then results << store.changes
    when "remove" then store.remove(first)
    when "copy" then store.copy(first, rest)
    when "begin" then store.begin
    when "commit" then store.commit
    when "rollback" then store.finish
    else raise "unknown command: #{command}"
    end
  end
  results
end
