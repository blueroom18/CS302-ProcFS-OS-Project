#!/usr/bin/env python3
"""
script.py - Convert a PDF to a Markdown (.md) file in the same directory.
Usage: python3 script.py /path/to/file.pdf

This script tries to use PyMuPDF (pymupdf) first for reliable text extraction,
and falls back to pdfminer.six if PyMuPDF is not available.
"""

import argparse
import os
import sys


def extract_with_pymupdf(path):
    import fitz
    doc = fitz.open(path)
    parts = []
    for page in doc:
        text = page.get_text("text")
        if text:
            parts.append(text)
    return "\n\n".join(parts)


def extract_with_pdfminer(path):
    from pdfminer.high_level import extract_text
    return extract_text(path)


def normalize_text_for_md(text: str) -> str:
    # Minimal normalization: trim trailing spaces and ensure paragraphs separated
    lines = [line.rstrip() for line in text.splitlines()]
    out_lines = []
    prev_blank = False
    for ln in lines:
        if ln.strip() == "":
            if not prev_blank:
                out_lines.append("")
            prev_blank = True
        else:
            out_lines.append(ln)
            prev_blank = False
    return "\n".join(out_lines).strip() + "\n"


def main():
    parser = argparse.ArgumentParser(description="Convert PDF to Markdown (.md) in same directory")
    parser.add_argument("pdf", help="Path to the PDF file")
    args = parser.parse_args()

    pdf_path = args.pdf
    if not os.path.isfile(pdf_path):
        print(f"Error: file not found: {pdf_path}", file=sys.stderr)
        sys.exit(2)

    # Try PyMuPDF first
    text = None
    try:
        text = extract_with_pymupdf(pdf_path)
    except Exception:
        try:
            text = extract_with_pdfminer(pdf_path)
        except Exception as e:
            print("Failed to extract text with PyMuPDF and pdfminer:", e, file=sys.stderr)
            sys.exit(3)

    if not text:
        print("No text extracted from PDF.", file=sys.stderr)
        sys.exit(4)

    md = normalize_text_for_md(text)

    base, _ = os.path.splitext(pdf_path)
    out_path = base + ".md"
    try:
        with open(out_path, "w", encoding="utf-8") as f:
            f.write(md)
    except Exception as e:
        print(f"Failed to write output file: {e}", file=sys.stderr)
        sys.exit(5)

    print(out_path)


if __name__ == "__main__":
    main()
