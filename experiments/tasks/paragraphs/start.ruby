def paragraphs(text, width)
  result = text.split("\n\n", -1).map do |paragraph|
    indent = paragraph.start_with?("-") ? "  " : ""
    lines = []
    line = ""
    paragraph.split.each do |word|
      if line.empty?
        line = word
      elsif line.length + word.length <= width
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
