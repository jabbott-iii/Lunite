def paragraphs(text, width)
  parts = text.split(/\n{2,}/).map { |part| part.delete_prefix("\n") }.reject(&:empty?)
  result = parts.map do |paragraph|
    indent = paragraph.start_with?("- ") ? "  " : ""
    lines = []
    line = ""
    paragraph.split.each do |word|
      if line.empty?
        line = word
      elsif line.length + 1 + word.length <= width
        line += " #{word}"
      else
        lines << line
        line = indent + word
      end
    end
    lines << line
    lines.join("\n")
  end
  result.join("\n\n")
end
