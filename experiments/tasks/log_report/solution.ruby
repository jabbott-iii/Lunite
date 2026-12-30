LINE = /\A\d{4}-\d\d-\d\d \d\d:\d\d:\d\d ([A-Z]+) (.+)\z/

def log_report(text, top)
  levels, messages, invalid = Hash.new(0), Hash.new(0), 0
  text.each_line(chomp: true) do |line|
    next if line.empty?
    if match = LINE.match(line)
      levels[match[1]] += 1
      messages[match[2]] += 1
    else
      invalid += 1
    end
  end
  ranked = messages.sort_by { |message, count| [-count, message] }
  { "levels" => levels, "top" => ranked.first(top), "invalid" => invalid }
end
