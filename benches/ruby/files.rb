require "tempfile"
def f
  file = Tempfile.new("files")
  i = 0
  while i < 400000
    file.write(i * 7 % 1000, "\n")
    i += 1
  end
  file.close
  sum, lines = 0, 0
  File.foreach(file.path) do |line|
    sum = sum + line.to_i
    lines = lines + 1
  end
  file.unlink
  puts "#{lines} #{sum}"
end
f
