FILENAME = thesis

all: $(FILENAME).tex
	pdflatex $(FILENAME).tex
	biber $(FILENAME)
	makeglossaries $(FILENAME)
	pdflatex $(FILENAME).tex
	pdflatex $(FILENAME).tex
